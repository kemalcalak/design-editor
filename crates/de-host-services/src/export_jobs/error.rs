//! Why an export job could not be started, joined or reported.

/// Failure domain of [`super::ExportJobs`]. `Display` is the sentence the
/// MCP tools return.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportJobError {
    /// `exportId` is not a plain file-name-safe id.
    InvalidId(String),
    /// The id already names an export with other arguments or output.
    Conflict { export_id: String, detail: String },
    /// The document is not the one the interrupted export was rendering.
    SourceChanged { export_id: String },
    /// The export finished, but its files were replaced or removed since.
    Stale { export_id: String },
    /// Another process is writing the same files right now.
    OutputBusy { by: String },
    /// The plan is empty: no frame of the active page can be exported.
    NothingToExport,
    /// Too many exports are already waiting in this process.
    TooMany,
    /// No export matches the query.
    NotFound { what: String },
    /// A status query named neither an export nor a location.
    MissingQuery,
    /// This process gave the export up, and its record is gone too.
    Stopped { export_id: String, reason: String },
    /// The job folder or journal could not be read or written.
    Record { path: String, detail: String },
}

impl ExportJobError {
    pub(super) fn record(path: &std::path::Path, error: impl std::fmt::Display) -> Self {
        Self::Record {
            path: path.display().to_string(),
            detail: error.to_string(),
        }
    }

    /// Whether the caller's arguments are at fault, rather than the machine.
    pub fn is_argument_error(&self) -> bool {
        !matches!(
            self,
            Self::Record { .. } | Self::TooMany | Self::Stopped { .. }
        )
    }
}

impl std::fmt::Display for ExportJobError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidId(id) => write!(
                f,
                "exportId {id:?} is not valid: use 1 to 64 letters, digits, '-' or '_'"
            ),
            Self::Conflict { export_id, detail } => write!(
                f,
                "export {export_id} already exists with {detail}: use a new exportId for another export"
            ),
            Self::SourceChanged { export_id } => write!(
                f,
                "export {export_id} was interrupted and the document or its active page is no longer \
                 the one it was rendering, so it cannot be finished: start a new export"
            ),
            Self::Stale { export_id } => write!(
                f,
                "export {export_id} finished, but its files were replaced or removed since: \
                 start a new export"
            ),
            Self::OutputBusy { by } => write!(
                f,
                "export {by} is writing the same files in another process: wait for it, or \
                 export somewhere else"
            ),
            Self::NothingToExport => {
                f.write_str("the active page has no exportable top-level frames")
            }
            Self::TooMany => f.write_str("too many exports are already waiting: try again later"),
            Self::NotFound { what } => write!(
                f,
                "{what}: the server does not know it. After a server restart, pass the export's \
                 outputDir or outputPath as location"
            ),
            Self::Stopped { export_id, reason } => {
                write!(f, "export {export_id} stopped before it ended: {reason}")
            }
            Self::MissingQuery => {
                f.write_str("exportId or location (the export's outputDir or outputPath) is required")
            }
            Self::Record { path, detail } => {
                write!(f, "cannot record the export at {path}: {detail}")
            }
        }
    }
}

impl std::error::Error for ExportJobError {}
