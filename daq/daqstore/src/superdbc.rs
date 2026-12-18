use std::{error, fmt, fs, io, path};

/// Errors produced when loading a SuperDBC JSON file from disk.
#[derive(Debug)]
pub enum LoadError {
    Io(io::Error),
    Parse(daqcore::superdbc::error::ParseError),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "cannot read SuperDBC: {error}"),
            Self::Parse(error) => write!(f, "{error}"),
        }
    }
}

impl error::Error for LoadError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Parse(error) => Some(error),
        }
    }
}

impl From<io::Error> for LoadError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<daqcore::superdbc::error::ParseError> for LoadError {
    fn from(error: daqcore::superdbc::error::ParseError) -> Self {
        Self::Parse(error)
    }
}

/// Read and parse a SuperDBC JSON database file from the local filesystem.
pub fn load(path: &path::Path) -> Result<daqcore::superdbc::database::Database, LoadError> {
    let json = fs::read_to_string(path)?;
    Ok(daqcore::superdbc::database::Database::from_json(&json)?)
}
