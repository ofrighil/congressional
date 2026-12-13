#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Core(#[from] congressional_core::error::Error),
    #[error("request to {url} failed: {message}")]
    Transport { url: String, message: String },
    #[error(transparent)]
    Model(#[from] crate::model::ModelError),
}

pub type Result<T> = std::result::Result<T, Error>;
