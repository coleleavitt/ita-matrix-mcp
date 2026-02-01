use thiserror::Error;

#[derive(Debug, Error)]
pub enum McpServerError {
    #[error("ita api error: {message}")]
    Api { message: String },
    #[error("json error: {source}")]
    Json {
        #[from]
        source: serde_json::Error,
    },
    #[error("ita client error: {0}")]
    Ita(#[from] ita_matrix::ItaError),
}

impl From<McpServerError> for rmcp::ErrorData {
    fn from(error: McpServerError) -> Self {
        rmcp::ErrorData::internal_error(error.to_string(), None)
    }
}
