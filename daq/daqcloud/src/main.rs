mod consts;

use std::io;

#[tokio::main]
async fn main() -> io::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let app = axum::Router::new().route("/healthz", axum::routing::get(|| async { "ok\n" }));

    let listener = tokio::net::TcpListener::bind(consts::BIND_ADDR).await?;
    log::info!("daqcloud listening on http://{}", listener.local_addr()?);

    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            if let Err(error) = tokio::signal::ctrl_c().await {
                log::error!("Could not listen for shutdown: {error}");
            }
        })
        .await
}
