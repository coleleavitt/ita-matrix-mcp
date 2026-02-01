use std::sync::Arc;

use rmcp::{
    ErrorData as McpError, ServerHandler,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::*,
    schemars, tool, tool_handler, tool_router,
};
use serde::Deserialize;

use ita_matrix::ItaClient;
use ita_matrix::model::common::Cabin;
use ita_matrix::model::search::SearchRequest;
use ita_matrix::model::summarize::SummarizeRequest;

use crate::error::McpServerError;

#[derive(Clone)]
pub struct ItaServer {
    client: Arc<ItaClient>,
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl ItaServer {
    pub fn new() -> Result<Self, McpServerError> {
        let client = ItaClient::new()?;
        Ok(Self {
            client: Arc::new(client),
            tool_router: Self::tool_router(),
        })
    }

    #[tool(description = "Search flights by specific dates.")]
    async fn search_flights(
        &self,
        Parameters(params): Parameters<SearchFlightsParams>,
    ) -> Result<CallToolResult, McpError> {
        Self::require_non_empty_vec(&params.origins, "origins")?;
        Self::require_non_empty_vec(&params.destinations, "destinations")?;
        Self::require_non_empty(&params.depart_date, "depart_date")?;

        let origin_refs = Self::as_strs(&params.origins);
        let destination_refs = Self::as_strs(&params.destinations);

        let mut builder = SearchRequest::builder();
        builder = match params.return_date.as_deref() {
            Some(return_date) => {
                Self::require_non_empty(return_date, "return_date")?;
                builder.round_trip(
                    &origin_refs,
                    &destination_refs,
                    &params.depart_date,
                    return_date,
                )
            }
            None => builder.add_slice(&origin_refs, &destination_refs, &params.depart_date),
        };

        if let Some(cabin) = params.cabin.as_deref() {
            let parsed = Self::parse_cabin(cabin)?;
            builder = builder.cabin(parsed);
        }

        if let Some(adults) = params.adults {
            if adults == 0 {
                return Err(McpError::invalid_params("adults must be at least 1", None));
            }
            builder = builder.adults(adults);
        }

        if let Some(max_stops) = params.max_stops {
            builder = builder.max_stops(max_stops);
        }

        if let Some(sort) = params.sort.as_deref() {
            Self::require_non_empty(sort, "sort")?;
            builder = builder.sort(sort);
        }

        if let Some(routing) = params.routing_codes.as_deref() {
            Self::require_non_empty(routing, "routing_codes")?;
            builder = builder.route_language(routing);
        }

        if let Some(extension) = params.extension_codes.as_deref() {
            Self::require_non_empty(extension, "extension_codes")?;
            builder = builder.command_line(extension);
        }

        let request = builder.build();

        #[cfg(debug_assertions)]
        {
            let _ = dbg!(&request);
        }

        let response = self
            .client
            .search(&request)
            .await
            .map_err(McpServerError::from)
            .map_err(McpError::from)
            .context("search request failed")?;
        Self::json_result(&response)
    }

    #[tool(description = "Search flight calendar availability.")]
    async fn search_calendar(
        &self,
        Parameters(params): Parameters<SearchCalendarParams>,
    ) -> Result<CallToolResult, McpError> {
        Self::require_non_empty_vec(&params.origins, "origins")?;
        Self::require_non_empty_vec(&params.destinations, "destinations")?;
        Self::require_non_empty(&params.start_date, "start_date")?;
        Self::require_non_empty(&params.end_date, "end_date")?;

        let origin_refs = Self::as_strs(&params.origins);
        let destination_refs = Self::as_strs(&params.destinations);

        let request = match (params.return_start.as_deref(), params.return_end.as_deref()) {
            (Some(return_start), Some(return_end)) => {
                Self::require_non_empty(return_start, "return_start")?;
                Self::require_non_empty(return_end, "return_end")?;
                SearchRequest::calendar_round_trip(
                    &origin_refs,
                    &destination_refs,
                    &params.start_date,
                    &params.end_date,
                    return_start,
                    return_end,
                )
            }
            (None, None) => SearchRequest::calendar(
                &origin_refs,
                &destination_refs,
                &params.start_date,
                &params.end_date,
            ),
            _ => {
                return Err(McpError::invalid_params(
                    "return_start and return_end must be provided together",
                    None,
                ));
            }
        };

        let response = self
            .client
            .search(&request)
            .await
            .map_err(McpServerError::from)
            .map_err(McpError::from)
            .context("calendar search request failed")?;
        Self::json_result(&response)
    }

    #[tool(description = "Retrieve booking details for a solution.")]
    async fn booking_details(
        &self,
        Parameters(params): Parameters<BookingDetailsParams>,
    ) -> Result<CallToolResult, McpError> {
        Self::require_non_empty(&params.solution_set, "solution_set")?;
        Self::require_non_empty(&params.session, "session")?;
        Self::require_non_empty(&params.solution_id, "solution_id")?;

        let request = SummarizeRequest::booking_details(
            &params.solution_set,
            &params.session,
            &params.solution_id,
        );
        let response = self
            .client
            .summarize(&request)
            .await
            .map_err(McpServerError::from)
            .map_err(McpError::from)
            .context("booking details request failed")?;
        Self::json_result(&response)
    }

    #[tool(description = "Retrieve fare rules for a solution.")]
    async fn fare_rules(
        &self,
        Parameters(params): Parameters<FareRulesParams>,
    ) -> Result<CallToolResult, McpError> {
        Self::require_non_empty(&params.solution_set, "solution_set")?;
        Self::require_non_empty(&params.session, "session")?;
        Self::require_non_empty(&params.solution_id, "solution_id")?;

        let pricing_index = params.pricing_index.unwrap_or(0);
        let slice_index = params.slice_index.unwrap_or(0);
        let request = SummarizeRequest::fare_rules(
            &params.solution_set,
            &params.session,
            &params.solution_id,
            pricing_index,
            slice_index,
        );
        let response = self
            .client
            .summarize(&request)
            .await
            .map_err(McpServerError::from)
            .map_err(McpError::from)
            .context("fare rules request failed")?;
        Self::json_result(&response)
    }

    #[tool(description = "Autocomplete airport or city names.")]
    async fn autocomplete(
        &self,
        Parameters(params): Parameters<AutocompleteParams>,
    ) -> Result<CallToolResult, McpError> {
        Self::require_non_empty(&params.query, "query")?;
        let max_results = params.max_results.unwrap_or(10);
        if max_results == 0 {
            return Err(McpError::invalid_params(
                "max_results must be greater than 0",
                None,
            ));
        }
        let response = self
            .client
            .autocomplete(&params.query, max_results)
            .await
            .map_err(McpServerError::from)
            .map_err(McpError::from)
            .context("autocomplete request failed")?;
        Self::json_result(&response)
    }

    #[tool(description = "Lookup an airport by IATA code.")]
    async fn lookup_airport(
        &self,
        Parameters(params): Parameters<LookupAirportParams>,
    ) -> Result<CallToolResult, McpError> {
        Self::require_non_empty(&params.code, "code")?;
        let response = self
            .client
            .lookup_airport(&params.code)
            .await
            .map_err(McpServerError::from)
            .map_err(McpError::from)
            .context("lookup airport request failed")?;
        Self::json_result(&response)
    }

    #[tool(description = "List supported currencies.")]
    async fn currencies(
        &self,
        Parameters(_params): Parameters<CurrenciesParams>,
    ) -> Result<CallToolResult, McpError> {
        let response = self
            .client
            .currencies()
            .await
            .map_err(McpServerError::from)
            .map_err(McpError::from)
            .context("currencies request failed")?;
        let view = response
            .into_iter()
            .map(|currency| CurrencyView {
                code: currency.code,
                display_name: currency.display_name,
            })
            .collect::<Vec<_>>();
        Self::json_result(&view)
    }

    fn json_result<T: serde::Serialize>(value: &T) -> Result<CallToolResult, McpError> {
        let text = serde_json::to_string_pretty(value)
            .map_err(|e| McpError::internal_error(format!("json serialization error: {e}"), None))
            .context("failed to serialize tool response")?;
        Ok(CallToolResult::success(vec![Content::text(text)]))
    }

    fn parse_cabin(value: &str) -> Result<Cabin, McpError> {
        Self::require_non_empty(value, "cabin")?;
        let normalized = value.trim().to_ascii_uppercase();
        match normalized.as_str() {
            "COACH" => Ok(Cabin::Coach),
            "PREMIUM_COACH" => Ok(Cabin::PremiumCoach),
            "BUSINESS" => Ok(Cabin::Business),
            "FIRST" => Ok(Cabin::First),
            _ => Err(McpError::invalid_params(
                format!("unknown cabin: {value}"),
                None,
            )),
        }
    }

    fn require_non_empty(value: &str, name: &str) -> Result<(), McpError> {
        if value.trim().is_empty() {
            return Err(McpError::invalid_params(
                format!("{name} must not be empty"),
                None,
            ));
        }
        Ok(())
    }

    fn require_non_empty_vec<T>(value: &[T], name: &str) -> Result<(), McpError> {
        if value.is_empty() {
            return Err(McpError::invalid_params(
                format!("{name} must not be empty"),
                None,
            ));
        }
        Ok(())
    }

    fn as_strs(values: &[String]) -> Vec<&str> {
        values.iter().map(String::as_str).collect()
    }
}

#[tool_handler]
impl ServerHandler for ItaServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            protocol_version: ProtocolVersion::V_2024_11_05,
            capabilities: ServerCapabilities::builder().enable_tools().build(),
            server_info: Implementation {
                name: "ita-matrix-mcp".to_string(),
                version: env!("CARGO_PKG_VERSION").to_string(),
                ..Default::default()
            },
            instructions: Some(
                "MCP server for ITA Matrix (Google Flights) flight search. \
                 Search flights, view booking details, fare rules, and airport information."
                    .to_string(),
            ),
        }
    }
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SearchFlightsParams {
    #[schemars(description = "Origin airport codes (e.g. [\"PHX\"]).")]
    pub origins: Vec<String>,
    #[schemars(description = "Destination airport codes (e.g. [\"DTW\"]).")]
    pub destinations: Vec<String>,
    #[schemars(description = "Departure date YYYY-MM-DD.")]
    pub depart_date: String,
    #[schemars(description = "Return date for round-trip (omit for one-way).")]
    pub return_date: Option<String>,
    #[schemars(description = "Cabin class: COACH, PREMIUM_COACH, BUSINESS, FIRST.")]
    pub cabin: Option<String>,
    #[schemars(description = "Number of adults (default 1).")]
    pub adults: Option<u8>,
    #[schemars(description = "Maximum stops.")]
    pub max_stops: Option<u32>,
    #[schemars(description = "Sort order.")]
    pub sort: Option<String>,
    #[schemars(description = "Routing codes (e.g. \"N\" nonstop, \"C:AA+\" American only, \"X:ORD\" via Chicago).")]
    pub routing_codes: Option<String>,
    #[schemars(description = "Extension codes (e.g. \"MAXSTOPS 2\", \"MAXDUR 6:45\", \"-CODESHARE\").")]
    pub extension_codes: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SearchCalendarParams {
    #[schemars(description = "Origin airport codes.")]
    pub origins: Vec<String>,
    #[schemars(description = "Destination airport codes.")]
    pub destinations: Vec<String>,
    #[schemars(description = "Calendar range start.")]
    pub start_date: String,
    #[schemars(description = "Calendar range end.")]
    pub end_date: String,
    #[schemars(description = "Return range start (for round-trip calendar).")]
    pub return_start: Option<String>,
    #[schemars(description = "Return range end (for round-trip calendar).")]
    pub return_end: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct BookingDetailsParams {
    #[schemars(description = "Solution set identifier.")]
    pub solution_set: String,
    #[schemars(description = "Session identifier.")]
    pub session: String,
    #[schemars(description = "Full solution ID format: \"{solutionSet}/{solutionId}\".")]
    pub solution_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FareRulesParams {
    #[schemars(description = "Solution set identifier.")]
    pub solution_set: String,
    #[schemars(description = "Session identifier.")]
    pub session: String,
    #[schemars(description = "Full solution ID format: \"{solutionSet}/{solutionId}\".")]
    pub solution_id: String,
    #[schemars(description = "Pricing index (default 0).")]
    pub pricing_index: Option<u32>,
    #[schemars(description = "Slice index (default 0).")]
    pub slice_index: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AutocompleteParams {
    #[schemars(description = "Airport/city name to search.")]
    pub query: String,
    #[schemars(description = "Max results (default 10).")]
    pub max_results: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct LookupAirportParams {
    #[schemars(description = "IATA airport code.")]
    pub code: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CurrenciesParams {}

#[derive(Debug, serde::Serialize)]
struct CurrencyView {
    code: String,
    display_name: String,
}

trait McpContext<T> {
    fn context(self, message: &str) -> Result<T, McpError>;
}

impl<T> McpContext<T> for Result<T, McpError> {
    fn context(self, message: &str) -> Result<T, McpError> {
        self.map_err(|err| McpError::internal_error(format!("{message}: {err}"), None))
    }
}
