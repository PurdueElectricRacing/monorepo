use std::path;

/// Serve static daqweb assets with SPA fallback to index.html for client-side routes.
pub fn mount(router: axum::Router, static_dir: &path::Path) -> axum::Router {
    let index = static_dir.join("index.html");
    let files = tower_http::services::ServeDir::new(static_dir)
        .fallback(tower_http::services::ServeFile::new(index));
    router.fallback_service(files)
}
