use std::{net, num};

pub const DEFAULT_BIND_ADDR: net::SocketAddr =
    net::SocketAddr::V4(net::SocketAddrV4::new(net::Ipv4Addr::UNSPECIFIED, 3000));

pub const DEFAULT_STORE_DIR: &str = "daqstore";

/// Cap cached partition readers because each holds an active-signal set in RAM.
pub const DEFAULT_PARTITION_READER_CACHE: num::NonZeroUsize =
    num::NonZeroUsize::new(64).expect("non-zero");

pub const IMMUTABLE_CACHE_CONTROL: &str = "public, max-age=31536000, immutable";
