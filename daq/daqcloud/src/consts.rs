use std::net;

pub const DEFAULT_BIND_ADDR: net::SocketAddr =
    net::SocketAddr::V4(net::SocketAddrV4::new(net::Ipv4Addr::UNSPECIFIED, 3000));

pub const DEFAULT_STORE_DIR: &str = "daqstore";

pub const IMMUTABLE_CACHE_CONTROL: &str = "public, max-age=31536000, immutable";
