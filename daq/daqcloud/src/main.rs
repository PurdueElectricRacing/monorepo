mod consts;
mod error;
mod rate_limit;
mod routes;
mod state;
mod static_files;
#[cfg(test)]
mod tests;

use clap::Parser as _;
use std::{io, net, num, path};

#[derive(clap::Parser)]
#[command(
    name = "daqcloud",
    about = "Stateless HTTP telemetry server over daqstore"
)]
struct Cli {
    #[arg(long, env = "DAQCLOUD_BIND", default_value_t = consts::DEFAULT_BIND_ADDR)]
    bind: net::SocketAddr,

    #[arg(long, env = "DAQCLOUD_STORE_DIR", default_value = consts::DEFAULT_STORE_DIR)]
    store_dir: path::PathBuf,

    #[arg(long, env = "DAQCLOUD_STATIC_DIR")]
    static_dir: Option<path::PathBuf>,

    #[arg(long, env = "DAQCLOUD_RATE_LIMIT_RPS", default_value_t = consts::DEFAULT_RATE_LIMIT_RPS)]
    rate_limit_rps: num::NonZeroU32,

    #[arg(long, env = "DAQCLOUD_RATE_LIMIT_BURST", default_value_t = consts::DEFAULT_RATE_LIMIT_BURST)]
    rate_limit_burst: num::NonZeroU32,
}

#[tokio::main]
async fn main() -> io::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let cli = Cli::parse();
    if let Some(dir) = &cli.static_dir
        && !dir.is_dir()
    {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("static directory not found: {}", dir.display()),
        ));
    }

    let app_state = state::AppState::open(&cli.store_dir)
        .map_err(|err| io::Error::other(format!("failed to open daqstore: {err}")))?;
    let app = routes::router(
        app_state,
        routes::RouterConfig {
            rate_limit: rate_limit::RateLimitConfig {
                requests_per_sec: cli.rate_limit_rps,
                burst: cli.rate_limit_burst,
            },
            static_dir: cli.static_dir.as_deref(),
        },
    );

    let listener = tokio::net::TcpListener::bind(cli.bind).await?;
    log::info!(
        "daqcloud listening on http://{} (store: {}, static: {})",
        listener.local_addr()?,
        cli.store_dir.display(),
        cli.static_dir
            .as_deref()
            .map(|dir| dir.display().to_string())
            .unwrap_or_else(|| "disabled".to_owned()),
    );

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<net::SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            log::error!("Could not listen for shutdown: {error}");
        }
    })
    .await
}
