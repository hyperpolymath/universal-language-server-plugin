// SPDX-License-Identifier: MPL-2.0
// Copyright (c) Jonathan D.A. Jewell <j.d.a.jewell@open.ac.uk>
//! Peer-to-peer transport tests: real sockets and real wire protocols.
//!
//! These replace the expired p2p waiver. Each test binds port 0, learns the
//! real address, and speaks the actual protocol a peer would speak:
//! HTTP/1.1 over TCP, WebSocket frames, and Content-Length-framed LSP
//! JSON-RPC. Nothing here calls a handler function directly.

use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use universal_connector_server::{http, lsp, websocket, ServerConfig, ServerState};

const TIMEOUT: Duration = Duration::from_secs(10);

fn test_state() -> Arc<ServerState> {
    Arc::new(ServerState::new(ServerConfig::default()))
}

/// Send one raw HTTP/1.1 request over a fresh TCP connection and return
/// (status, headers, body).
async fn http_request(addr: std::net::SocketAddr, request: &str) -> (u16, String, String) {
    let mut stream = tokio::time::timeout(TIMEOUT, TcpStream::connect(addr))
        .await
        .expect("connect timed out")
        .expect("connect failed");
    stream
        .write_all(request.as_bytes())
        .await
        .expect("write failed");
    let mut raw = String::new();
    tokio::time::timeout(TIMEOUT, stream.read_to_string(&mut raw))
        .await
        .expect("read timed out")
        .expect("read failed");
    let (head, body) = raw
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("malformed HTTP response: {raw:?}"));
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("no status in response head: {head:?}"));
    (status, head.to_lowercase(), body.to_string())
}

fn get(path: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n")
}

fn post_json(path: &str, body: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nhost: localhost\r\ncontent-type: application/json\r\n\
         content-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

async fn spawn_http(state: Arc<ServerState>) -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(http::serve_http_on(listener, state));
    addr
}

#[tokio::test]
async fn http_transport_end_to_end() {
    let state = test_state();
    let addr = spawn_http(Arc::clone(&state)).await;

    // Health over the wire.
    let (status, _, body) = http_request(addr, &get("/api/health")).await;
    assert_eq!(status, 200);
    let health: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(health["status"], "healthy");

    // Conversion over the wire.
    let payload = r##"{"content":"# Hello World","from":"markdown","to":"html"}"##;
    let (status, _, body) = http_request(addr, &post_json("/api/convert", payload)).await;
    assert_eq!(status, 200, "convert body: {body}");
    let converted: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert!(
        converted["content"].as_str().unwrap().contains("<h1>"),
        "converted: {converted}"
    );

    // Invalid format is a real 400, not a panic or a 500.
    let payload = r##"{"content":"x","from":"nope","to":"html"}"##;
    let (status, _, body) = http_request(addr, &post_json("/api/convert", payload)).await;
    assert_eq!(status, 400, "invalid-format body: {body}");

    // Document lifecycle: seed via the shared store, then list/get/delete
    // purely over HTTP.
    let doc = state.documents.upsert(
        "file:///p2p.md".to_string(),
        "# P2P".to_string(),
        "markdown".to_string(),
    );
    let (status, _, body) = http_request(addr, &get("/api/documents")).await;
    assert_eq!(status, 200);
    let list: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(list["count"], 1);
    assert_eq!(list["documents"][0]["uri"], "file:///p2p.md");

    let (status, _, body) =
        http_request(addr, &get(&format!("/api/documents/{}", doc.id))).await;
    assert_eq!(status, 200);
    let fetched: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(fetched["content"], "# P2P");

    let delete = format!(
        "DELETE /api/documents/{} HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n",
        doc.id
    );
    let (status, _, _) = http_request(addr, &delete).await;
    assert_eq!(status, 204);
    let (status, _, _) =
        http_request(addr, &get(&format!("/api/documents/{}", doc.id))).await;
    assert_eq!(status, 404, "deleted document must stay deleted");

    // Validate and stats endpoints.
    let payload = r##"{"content":"# Ok","format":"markdown"}"##;
    let (status, _, body) = http_request(addr, &post_json("/api/validate", payload)).await;
    assert_eq!(status, 200, "validate body: {body}");
    let (status, _, body) = http_request(addr, &get("/api/stats")).await;
    assert_eq!(status, 200);
    let stats: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(stats["document_count"], 0);

    // CORS preflight gets an allow-origin header back.
    let preflight = "OPTIONS /api/convert HTTP/1.1\r\nhost: localhost\r\n\
                     origin: http://example.test\r\n\
                     access-control-request-method: POST\r\nconnection: close\r\n\r\n";
    let (status, headers, _) = http_request(addr, preflight).await;
    assert!(status < 300, "preflight status {status}");
    assert!(
        headers.contains("access-control-allow-origin"),
        "preflight headers: {headers}"
    );
}

#[tokio::test]
async fn websocket_transport_end_to_end() {
    let state = test_state();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(websocket::run_websocket_server_on(listener, state));

    let (mut ws, _) = tokio::time::timeout(
        TIMEOUT,
        tokio_tungstenite::connect_async(format!("ws://{addr}/")),
    )
    .await
    .expect("ws connect timed out")
    .expect("ws connect failed");

    // Application-level Ping is answered with Pong.
    ws.send(Message::Text(r#"{"type":"Ping"}"#.to_string()))
        .await
        .unwrap();
    let reply = tokio::time::timeout(TIMEOUT, ws.next())
        .await
        .expect("pong timed out")
        .expect("stream ended")
        .expect("ws error");
    let text = reply.into_text().expect("reply was not text");
    let msg: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(msg["type"], "Pong", "ping reply: {msg}");

    // Garbage gets an Error frame, and the connection survives it.
    ws.send(Message::Text("not json".to_string())).await.unwrap();
    let reply = tokio::time::timeout(TIMEOUT, ws.next())
        .await
        .expect("error reply timed out")
        .expect("stream ended")
        .expect("ws error");
    let msg: serde_json::Value =
        serde_json::from_str(&reply.into_text().unwrap()).unwrap();
    assert_eq!(msg["type"], "Error", "garbage reply: {msg}");

    ws.send(Message::Text(r#"{"type":"Ping"}"#.to_string()))
        .await
        .unwrap();
    let reply = tokio::time::timeout(TIMEOUT, ws.next())
        .await
        .expect("second pong timed out")
        .expect("stream ended")
        .expect("ws error");
    let msg: serde_json::Value =
        serde_json::from_str(&reply.into_text().unwrap()).unwrap();
    assert_eq!(msg["type"], "Pong", "connection must survive bad input");

    ws.close(None).await.ok();
}

/// Frame one LSP JSON-RPC message with its Content-Length header.
fn lsp_frame(value: &serde_json::Value) -> Vec<u8> {
    let body = serde_json::to_vec(value).unwrap();
    let mut framed = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    framed.extend_from_slice(&body);
    framed
}

/// Read framed LSP messages until one carries `id`, returning it.
/// Notifications seen on the way are collected into `seen`.
async fn lsp_wait_for_id(
    rx: &mut mpsc::UnboundedReceiver<serde_json::Value>,
    id: i64,
    seen: &mut Vec<serde_json::Value>,
) -> serde_json::Value {
    loop {
        let msg = tokio::time::timeout(TIMEOUT, rx.recv())
            .await
            .unwrap_or_else(|_| panic!("timed out waiting for LSP id {id}; seen: {seen:?}"))
            .expect("LSP stream ended");
        if msg.get("id").and_then(serde_json::Value::as_i64) == Some(id) {
            return msg;
        }
        seen.push(msg);
    }
}

#[tokio::test]
async fn lsp_transport_end_to_end_and_shared_state() {
    let state = test_state();
    let http_addr = spawn_http(Arc::clone(&state)).await;

    let (client, server) = tokio::io::duplex(64 * 1024);
    let (server_read, server_write) = tokio::io::split(server);
    let server_task = tokio::spawn(lsp::serve_lsp(
        Arc::clone(&state),
        server_read,
        server_write,
    ));
    let (client_read, mut client_write) = tokio::io::split(client);

    // Reader task: parse Content-Length framing like a real editor would.
    let (tx, mut rx) = mpsc::unbounded_channel::<serde_json::Value>();
    tokio::spawn(async move {
        let mut reader = BufReader::new(client_read);
        loop {
            let mut content_length: Option<usize> = None;
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line).await {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {}
                }
                let line = line.trim_end();
                if line.is_empty() {
                    break;
                }
                if let Some(value) = line.strip_prefix("Content-Length:") {
                    content_length = value.trim().parse().ok();
                }
            }
            let Some(len) = content_length else { return };
            let mut body = vec![0u8; len];
            if reader.read_exact(&mut body).await.is_err() {
                return;
            }
            let Ok(value) = serde_json::from_slice::<serde_json::Value>(&body) else {
                return;
            };
            if tx.send(value).is_err() {
                return;
            }
        }
    });

    let mut seen = Vec::new();

    // initialize handshake.
    client_write
        .write_all(&lsp_frame(&serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"processId": null, "rootUri": null, "capabilities": {}}
        })))
        .await
        .unwrap();
    let init = lsp_wait_for_id(&mut rx, 1, &mut seen).await;
    assert_eq!(
        init["result"]["serverInfo"]["name"], "Universal Language Connector",
        "initialize result: {init}"
    );
    assert_eq!(init["result"]["capabilities"]["hoverProvider"], true);

    client_write
        .write_all(&lsp_frame(&serde_json::json!({
            "jsonrpc": "2.0", "method": "initialized", "params": {}
        })))
        .await
        .unwrap();

    // Open a document through LSP...
    let uri = "file:///shared.md";
    client_write
        .write_all(&lsp_frame(&serde_json::json!({
            "jsonrpc": "2.0", "method": "textDocument/didOpen",
            "params": {"textDocument": {
                "uri": uri, "languageId": "markdown", "version": 1,
                "text": "# Shared\n\nhello peer world"
            }}
        })))
        .await
        .unwrap();

    // ...hover sees it...
    client_write
        .write_all(&lsp_frame(&serde_json::json!({
            "jsonrpc": "2.0", "id": 2, "method": "textDocument/hover",
            "params": {"textDocument": {"uri": uri},
                       "position": {"line": 0, "character": 0}}
        })))
        .await
        .unwrap();
    let hover = lsp_wait_for_id(&mut rx, 2, &mut seen).await;
    let hover_text = hover["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_else(|| panic!("hover result: {hover}"));
    assert!(hover_text.contains("Words"), "hover: {hover_text}");

    // ...executeCommand converts it...
    client_write
        .write_all(&lsp_frame(&serde_json::json!({
            "jsonrpc": "2.0", "id": 3, "method": "workspace/executeCommand",
            "params": {"command": "convert.toHtml", "arguments": [uri]}
        })))
        .await
        .unwrap();
    let converted = lsp_wait_for_id(&mut rx, 3, &mut seen).await;
    assert!(
        converted["result"]["content"]
            .as_str()
            .unwrap_or_else(|| panic!("executeCommand result: {converted}"))
            .contains("<h1>"),
        "converted: {converted}"
    );

    // ...and the same document is visible to an HTTP peer: one shared
    // store behind both transports, which is the point of the server.
    let (status, _, body) = http_request(http_addr, &get("/api/documents")).await;
    assert_eq!(status, 200);
    let list: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(list["count"], 1, "documents over HTTP: {list}");
    assert_eq!(list["documents"][0]["uri"], uri);

    // Clean shutdown handshake ends the server task.
    client_write
        .write_all(&lsp_frame(&serde_json::json!({
            "jsonrpc": "2.0", "id": 4, "method": "shutdown", "params": null
        })))
        .await
        .unwrap();
    let shutdown = lsp_wait_for_id(&mut rx, 4, &mut seen).await;
    assert!(shutdown["result"].is_null(), "shutdown: {shutdown}");
    client_write
        .write_all(&lsp_frame(&serde_json::json!({
            "jsonrpc": "2.0", "method": "exit"
        })))
        .await
        .unwrap();
    // Closing our write half is the EOF a real editor closing stdio gives.
    client_write.shutdown().await.ok();
    drop(client_write);
    tokio::time::timeout(TIMEOUT, server_task)
        .await
        .expect("LSP server did not exit")
        .expect("LSP server task panicked")
        .expect("LSP server returned an error");
}
