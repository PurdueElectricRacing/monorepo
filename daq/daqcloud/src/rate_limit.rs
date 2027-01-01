use crate::error;
use std::{net, num, sync, time};

/// Bound tracked client IPs so random source addresses cannot grow memory without limit.
const MAX_TRACKED_IPS: num::NonZeroUsize = num::NonZeroUsize::new(10_000).expect("non-zero");

#[derive(Clone, Copy, Debug)]
pub struct RateLimitConfig {
    pub requests_per_sec: num::NonZeroU32,
    pub burst: num::NonZeroU32,
}

struct Bucket {
    tokens: f64,
    last_refill: time::Instant,
}

#[derive(Clone)]
pub struct RateLimiter {
    rps: f64,
    burst: f64,
    buckets: sync::Arc<sync::Mutex<lru::LruCache<net::IpAddr, Bucket>>>,
}

impl RateLimiter {
    pub fn new(config: RateLimitConfig) -> Self {
        Self {
            rps: f64::from(config.requests_per_sec.get()),
            burst: f64::from(config.burst.get()),
            buckets: sync::Arc::new(sync::Mutex::new(lru::LruCache::new(MAX_TRACKED_IPS))),
        }
    }

    /// Consume one token for the given client IP, or return the whole-second retry delay.
    fn check(&self, ip: net::IpAddr, now: time::Instant) -> Result<(), u64> {
        let mut buckets = self
            .buckets
            .lock()
            .unwrap_or_else(sync::PoisonError::into_inner);
        let bucket = buckets.get_or_insert_mut(ip, || Bucket {
            tokens: self.burst,
            last_refill: now,
        });

        let elapsed = now
            .saturating_duration_since(bucket.last_refill)
            .as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * self.rps).min(self.burst);
        bucket.last_refill = now;

        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(())
        } else {
            let deficit = 1.0 - bucket.tokens;
            let wait_secs = (deficit / self.rps).ceil().max(1.0) as u64;
            Err(wait_secs)
        }
    }
}

pub async fn middleware(
    axum::extract::State(limiter): axum::extract::State<RateLimiter>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Result<axum::response::Response, error::ApiError> {
    let client_ip = request
        .extensions()
        .get::<axum::extract::ConnectInfo<net::SocketAddr>>()
        .map(|info| info.0.ip())
        .unwrap_or(net::IpAddr::V4(net::Ipv4Addr::LOCALHOST));

    limiter
        .check(client_ip, time::Instant::now())
        .map_err(|retry_after_secs| error::ApiError::TooManyRequests { retry_after_secs })?;

    Ok(next.run(request).await)
}
