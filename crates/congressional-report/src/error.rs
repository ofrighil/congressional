#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("serializing report data")]
    Data(#[from] serde_json::Error),
    #[error("rendering report failed:\n{}", .diagnostics.join("\n"))]
    Typst { diagnostics: Vec<String> },
}

pub type Result<T> = std::result::Result<T, Error>;
