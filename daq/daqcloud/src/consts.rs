use std::{net, num};

pub const DEFAULT_BIND_ADDR: net::SocketAddr =
    net::SocketAddr::V4(net::SocketAddrV4::new(net::Ipv4Addr::UNSPECIFIED, 3000));

pub const DEFAULT_STORE_DIR: &str = "daqstore";

pub const DEFAULT_RATE_LIMIT_RPS: num::NonZeroU32 = num::NonZeroU32::new(200).expect("non-zero");
pub const DEFAULT_RATE_LIMIT_BURST: num::NonZeroU32 = num::NonZeroU32::new(400).expect("non-zero");

pub const IMMUTABLE_CACHE_CONTROL: &str = "public, max-age=31536000, immutable";
