pub mod config;
pub mod custom_http;
pub mod extractor;
pub mod runtime;
pub mod scheduler;
pub mod service;
pub mod template;

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceResult {
    pub amount: Option<String>,
    pub currency: Option<String>,
    pub stale: bool,
    pub error: Option<String>,
}
