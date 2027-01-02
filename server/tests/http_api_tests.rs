// SPDX-License-Identifier: MPL-2.0
// Copyright (c) Jonathan D.A. Jewell <j.d.a.jewell@open.ac.uk>
//! HTTP API integration tests (in-process router).
//!
//! These drive the real axum router with real requests and assert on
//! status and body. Socket-level transport tests live in
//! p2p_transport_tests.rs. The previous version of this file had empty
//! test bodies; that is what the expired p2p waiver was about.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use std::sync::Arc;
use tower::ServiceExt;
use universal_connector_server::{http, ServerConfig, ServerState};

fn test_app() -> (axum::Router, Arc<ServerState>) {
    let state = Arc::new(ServerState::new(ServerConfig::default()));
    (http::create_router(Arc::clone(&state)), state)
}

async fn body_json(response: axum::response::Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn post_json(uri: &str, payload: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap()
}

fn get(uri: &str) -> Request<Body> {
    Request::builder().uri(uri).body(Body::empty()).unwrap()
}

#[tokio::test]
async fn test_health_endpoint() {
    let (app, _) = test_app();
    let response = app.oneshot(get("/api/health")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["status"], "healthy");
    assert!(body["version"].is_string());
}

#[tokio::test]
async fn test_convert_endpoint_markdown_to_html() {
    let (app, _) = test_app();
    let response = app
        .oneshot(post_json(
            "/api/convert",
            serde_json::json!({"content": "# Test", "from": "markdown", "to": "html"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert!(body["content"].as_str().unwrap().contains("<h1>"));
}

#[tokio::test]
async fn test_convert_endpoint_invalid_format() {
    let (app, _) = test_app();
    let response = app
        .oneshot(post_json(
            "/api/convert",
            serde_json::json!({"content": "x", "from": "nope", "to": "html"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = body_json(response).await;
    assert!(body["error"].is_string());
}

#[tokio::test]
async fn test_list_documents_empty() {
    let (app, _) = test_app();
    let response = app.oneshot(get("/api/documents")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["count"], 0);
    assert!(body["documents"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn test_get_document_not_found() {
    let (app, _) = test_app();
    let response = app
        .oneshot(get("/api/documents/does-not-exist"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_delete_document_success() {
    let (app, state) = test_app();
    let doc = state.documents.upsert(
        "file:///delete-me.md".to_string(),
        "# Bye".to_string(),
        "markdown".to_string(),
    );
    let response = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/documents/{}", doc.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(state.documents.count(), 0);
}

#[tokio::test]
async fn test_validate_endpoint() {
    let (app, _) = test_app();
    let response = app
        .oneshot(post_json(
            "/api/validate",
            serde_json::json!({"content": "# Ok", "format": "markdown"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert!(body["valid"].is_boolean());
    assert!(body["diagnostics"].is_array());
}

#[tokio::test]
async fn test_stats_endpoint() {
    let (app, _) = test_app();
    let response = app.oneshot(get("/api/stats")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["document_count"], 0);
    assert!(body["version"].is_string());
}

#[tokio::test]
async fn test_cors_headers() {
    let (app, _) = test_app();
    let response = app
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/api/convert")
                .header("origin", "http://example.test")
                .header("access-control-request-method", "POST")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(response.status().is_success());
    assert!(
        response
            .headers()
            .contains_key("access-control-allow-origin"),
        "headers: {:?}",
        response.headers()
    );
}
