use crate::error;
use std::{net, num, sync, time};

/// Bound tracked client IPs so random source addresses cannot grow memory without limit.
const MAX_TRACKED_IPS: num::NonZeroUsize = num::NonZeroUsize::new(10_000).expect("non-zero");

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
    pub fn new(requests_per_sec: num::NonZeroU32, burst: num::NonZeroU32) -> Self {
        Self {
            rps: f64::from(requests_per_sec.get()),
            burst: f64::from(burst.get()),
            buckets: sync::Arc::new(sync::Mutex::new(lru::LruCache::new(MAX_TRACKED_IPS))),
        }
    }

    /// Consume one token for the given client IP, or return the whole-second retry delay.
    fn check(&self, ip: net::IpAddr) -> Result<(), num::NonZeroU64> {
        let now = time::Instant::now();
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
            let wait_secs = (deficit / self.rps).ceil() as u64;
            Err(num::NonZeroU64::new(wait_secs).unwrap_or(num::NonZeroU64::MIN))
        }
    }
}

/// Bucket IPv6 peers by /64 prefix so one host cannot rotate interface IDs to bypass limits.
fn rate_limit_key(ip: net::IpAddr) -> net::IpAddr {
    match ip.to_canonical() {
        net::IpAddr::V4(v4) => net::IpAddr::V4(v4),
        net::IpAddr::V6(v6) => {
            let [a, b, c, d, ..] = v6.segments();
            net::IpAddr::V6(net::Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0))
        }
    }
}

pub async fn middleware(
    axum::extract::State(limiter): axum::extract::State<RateLimiter>,
    axum::extract::ConnectInfo(addr): axum::extract::ConnectInfo<net::SocketAddr>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Result<axum::response::Response, error::ApiError> {
    limiter
        .check(rate_limit_key(addr.ip()))
        .map_err(|retry_after_secs| error::ApiError::TooManyRequests { retry_after_secs })?;

    Ok(next.run(request).await)
}
