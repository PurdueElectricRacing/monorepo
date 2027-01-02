mod consts;
mod error;
mod routes;
mod state;

use clap::Parser as _;
use std::{io, net, path};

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
}

#[tokio::main]
async fn main() -> io::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let cli = Cli::parse();
    let app_state = state::AppState::open(&cli.store_dir)
        .map_err(|err| io::Error::other(format!("failed to open daqstore: {err}")))?;
    let app = routes::router(app_state);

    let listener = tokio::net::TcpListener::bind(cli.bind).await?;
    log::info!(
        "daqcloud listening on http://{} (store: {})",
        listener.local_addr()?,
        cli.store_dir.display()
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
