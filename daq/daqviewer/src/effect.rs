#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CatalogSource {
    Local,
    Remote,
}

/// Declarative side effects drained once per frame by the desktop or web host.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    FetchTile(daqcore::query::tile::TileKey),
}

/// Asynchronous completions delivered by the host.
#[derive(Debug)]
pub enum HostEvent {
    TileLoaded {
        key: daqcore::query::tile::TileKey,
        series: daqcore::series::SignalSeries,
    },
    TileFailed {
        key: daqcore::query::tile::TileKey,
        error: String,
    },
    CatalogLoaded {
        source: CatalogSource,
        snapshot: daqcore::catalog::CatalogSnapshot,
    },
    SuperDbcLoaded {
        sha256: String,
        database: Box<daqcore::superdbc::database::Database>,
    },
}
