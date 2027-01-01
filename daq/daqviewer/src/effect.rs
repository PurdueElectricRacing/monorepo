use crate::action;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum CatalogSource {
    Local,
    Remote,
}

/// Declarative side effects drained once per frame by the desktop or web host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    FetchTile(daqcore::query::tile::TileKey),
    FetchSuperDbc(String),
    RefreshCatalog(CatalogSource),
    CopyShareUrl,
    CopyOrDownload(action::CopyOrDownloadPayload),
    DownloadFile {
        filename: String,
        mime: String,
        bytes: Vec<u8>,
    },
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
    CatalogFailed {
        source: CatalogSource,
        error: String,
    },
    SuperDbcLoaded {
        sha256: String,
        database: Box<daqcore::superdbc::database::Database>,
    },
    SuperDbcFailed {
        sha256: String,
        error: String,
    },
}
