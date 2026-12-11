//! Signaling placeholder (P3): 6-char rooms exchanging SDP/ICE between
//! peers so a WebRTC/QUIC data path (P2P or TURN relay) can start.
//! File bytes NEVER pass through this server.

use axum::{routing::get, Json, Router};
use serde::Serialize;

#[derive(Serialize)]
struct Health {
    ok: bool,
    service: &'static str,
}

async fn health() -> Json<Health> {
    Json(Health {
        ok: true,
        service: "easy-transfer-signaling (P3 placeholder)",
    })
}

#[tokio::main]
async fn main() {
    let app = Router::new().route("/health", get(health));
    let port = std::env::var("PORT").unwrap_or_else(|_| "8787".into());
    let listener = tokio::net::TcpListener::bind(format!("0.0.0.0:{port}"))
        .await
        .expect("bind signaling port");
    axum::serve(listener, app)
        .await
        .expect("signaling server");
}
