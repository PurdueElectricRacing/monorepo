use sha2::Digest as _;
use std::io::Write as _;
use std::{error, fmt, fs, io, path, process, sync};

pub const SUPERDBCS_DIR_NAME: &str = "superdbcs";

static NEXT_TEMP_ID: sync::atomic::AtomicU64 = sync::atomic::AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedSuperDbc {
    pub sha256: String,
    pub schema_version: String,
    pub byte_size: i64,
    pub path: path::PathBuf,
}

#[derive(Debug)]
pub enum ArchiveError {
    Io(io::Error),
    Parse(daqcore::superdbc::error::ParseError),
    InvalidHash(String),
    IntegrityMismatch {
        expected: String,
        actual: String,
        path: path::PathBuf,
    },
}

impl fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "SuperDBC archive filesystem error: {err}"),
            Self::Parse(err) => write!(f, "invalid SuperDBC document: {err}"),
            Self::InvalidHash(hash) => {
                write!(f, "invalid SuperDBC SHA-256 digest: {hash:?}")
            }
            Self::IntegrityMismatch {
                expected,
                actual,
                path,
            } => write!(
                f,
                "SuperDBC archive integrity mismatch at {} (expected {expected}, got {actual})",
                path.display()
            ),
        }
    }
}

impl error::Error for ArchiveError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Parse(err) => Some(err),
            Self::InvalidHash(_) | Self::IntegrityMismatch { .. } => None,
        }
    }
}

impl From<io::Error> for ArchiveError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<daqcore::superdbc::error::ParseError> for ArchiveError {
    fn from(err: daqcore::superdbc::error::ParseError) -> Self {
        Self::Parse(err)
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = sha2::Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = fmt::Write::write_fmt(&mut hex, format_args!("{byte:02x}"));
    }
    hex
}

fn is_valid_sha256(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Content-addressed on-disk archive storing immutable SuperDBC JSON blobs under superdbcs/.
#[derive(Debug, Clone)]
pub struct SuperDbcArchive {
    dir: path::PathBuf,
}

impl SuperDbcArchive {
    pub fn new(store_dir: &path::Path) -> Self {
        Self {
            dir: store_dir.join(SUPERDBCS_DIR_NAME),
        }
    }

    pub fn dir(&self) -> &path::Path {
        &self.dir
    }

    pub fn blob_path(&self, sha256: &str) -> Result<path::PathBuf, ArchiveError> {
        if !is_valid_sha256(sha256) {
            return Err(ArchiveError::InvalidHash(sha256.to_string()));
        }
        Ok(self.dir.join(format!("{sha256}.json")))
    }

    pub fn exists(&self, sha256: &str) -> Result<bool, ArchiveError> {
        Ok(self.blob_path(sha256)?.is_file())
    }

    /// Validate and atomically archive SuperDBC JSON bytes under their SHA-256 content address.
    ///
    /// Re-archiving identical bytes is idempotent and verifies the existing blob on disk.
    pub fn archive_bytes(&self, json_bytes: &[u8]) -> Result<ArchivedSuperDbc, ArchiveError> {
        let database = daqcore::superdbc::database::Database::from_json_bytes(json_bytes)?;
        let schema_version = database.schema_version().to_string();
        let sha256 = sha256_hex(json_bytes);
        let byte_size = i64::try_from(json_bytes.len()).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "SuperDBC payload exceeds i64 byte length",
            )
        })?;

        fs::create_dir_all(&self.dir)?;
        let dest = self.dir.join(format!("{sha256}.json"));

        if dest.exists() {
            let existing = fs::read(&dest)?;
            let actual = sha256_hex(&existing);
            if actual != sha256 {
                return Err(ArchiveError::IntegrityMismatch {
                    expected: sha256,
                    actual,
                    path: dest,
                });
            }
            return Ok(ArchivedSuperDbc {
                sha256,
                schema_version,
                byte_size,
                path: dest,
            });
        }

        // Stage inside the destination directory so the rename stays atomic on the same filesystem.
        let temp_path = self.create_temp_path(&sha256);
        let write_result = (|| -> io::Result<()> {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp_path)?;
            file.write_all(json_bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp_path, &dest)?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = fs::remove_file(&temp_path);
            return Err(ArchiveError::Io(err));
        }

        Ok(ArchivedSuperDbc {
            sha256,
            schema_version,
            byte_size,
            path: dest,
        })
    }

    pub fn archive_file(&self, source_path: &path::Path) -> Result<ArchivedSuperDbc, ArchiveError> {
        let bytes = fs::read(source_path)?;
        self.archive_bytes(&bytes)
    }

    /// Read raw archived SuperDBC bytes after verifying their SHA-256 digest matches the key.
    pub fn load_bytes(&self, sha256: &str) -> Result<Vec<u8>, ArchiveError> {
        let path = self.blob_path(sha256)?;
        let bytes = fs::read(&path)?;
        let actual = sha256_hex(&bytes);
        if actual != sha256 {
            return Err(ArchiveError::IntegrityMismatch {
                expected: sha256.to_string(),
                actual,
                path,
            });
        }
        Ok(bytes)
    }

    /// Read, verify, and parse an archived SuperDBC database.
    pub fn load_database(
        &self,
        sha256: &str,
    ) -> Result<daqcore::superdbc::database::Database, ArchiveError> {
        let bytes = self.load_bytes(sha256)?;
        Ok(daqcore::superdbc::database::Database::from_json_bytes(
            &bytes,
        )?)
    }

    fn create_temp_path(&self, sha256: &str) -> path::PathBuf {
        let seq = NEXT_TEMP_ID.fetch_add(1, sync::atomic::Ordering::Relaxed);
        let pid = process::id();
        self.dir.join(format!(".{sha256}.{pid}.{seq}.tmp"))
    }
}
