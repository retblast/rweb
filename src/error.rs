use derive_more::From;
use std::io;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, From)]
pub enum Error {
    Io(io::Error),
    Json(serde_json::Error),
    #[from(ignore)]
    EngineInit(String),
    #[from(ignore)]
    InvalidUrl(String),
    ChannelClosed,
    #[from(ignore)]
    MissingEnvironment(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(err) => write!(f, "I/O error: {err}"),
            Self::Json(err) => write!(f, "data format error: {err}"),
            Self::EngineInit(msg) => write!(f, "failed to start Ladybird engine: {msg}"),
            Self::InvalidUrl(url) => write!(f, "invalid address: {url}"),
            Self::ChannelClosed => write!(f, "browser engine connection closed"),
            Self::MissingEnvironment(name) => write!(f, "missing required setting: {name}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Json(err) => Some(err),
            Self::EngineInit(_)
            | Self::InvalidUrl(_)
            | Self::ChannelClosed
            | Self::MissingEnvironment(_) => None,
        }
    }
}
