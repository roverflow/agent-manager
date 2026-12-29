/// Why a command failed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The command cannot be understood.
    #[error("{0}. Run am --help to see the commands.")]
    Usage(String),
    /// The environment does not say where the user's files are.
    #[error("this user has no home folder")]
    NoHome,
    /// The app refused or failed.
    #[error(transparent)]
    App(#[from] am_core::Error),
    /// The backup refused or failed.
    #[error(transparent)]
    Backup(#[from] am_core::backup::Error),
    /// The output could not be written.
    #[error(transparent)]
    Output(#[from] std::io::Error),
    /// The output could not be written as JSON.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// What was done, or null when a conflict stopped all of it, and what went wrong.
    #[error("{}", .1.join("\n"))]
    Partly(serde_json::Value, Vec<String>),
}
