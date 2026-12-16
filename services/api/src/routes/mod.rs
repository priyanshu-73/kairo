//! HTTP routes. One file per area: `health`, and in M7 `auth`, `orgs`,
//! `entitlements`, `sync` and `policy`.

mod health;

use axum::routing::get;
use axum::Router;

/// All routes of the API.
pub fn router() -> Router {
    Router::new()
        .route("/healthz", get(health::live))
        .route("/readyz", get(health::ready))
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    #[tokio::test]
    async fn healthz_is_ok() {
        let res = super::router()
            .oneshot(Request::get("/healthz").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
    }
}
