//! Health checks for load balancers and Kubernetes.

use axum::Json;
use serde_json::{json, Value};

/// "Is the process alive?" Always yes if it can answer.
pub async fn live() -> Json<Value> {
    Json(json!({ "status": "ok", "version": env!("CARGO_PKG_VERSION") }))
}

/// "Can it serve traffic?" In M7 this also checks Postgres and Redis.
pub async fn ready() -> Json<Value> {
    Json(json!({ "status": "ready" }))
}
