//! Companion-server — аналог интеграции из оригинала
//! (`src/main/integrations/companion-server`), но на axum/tokio вместо
//! Fastify + socket.io. Слушает `0.0.0.0:9863` (порт оригинала).
//!
//! Маршруты API v1 (совместимы с оригиналом):
//! - `GET  /api/v1/state`    — текущее состояние плеера ([`PlayerState::to_api_v1`])
//! - `POST /api/v1/command`  — команда управления `{"command":"next",...}`
//! - `GET  /health`          — жив ли сервер
//!
//! Отличия от оригинала:
//! - realtime — обычный WebSocket `/api/v1/realtime` вместо socket.io
//!   (клиенты на socket.io нужно будет адаптировать — см. README);
//! - авторизация — статические Bearer-токены из конфига вместо
//!   флоу код→токен через окно авторизации; если токенов нет, доступ
//!   открыт всем в локальной сети (как и в оригинале до выдачи токена).

use crate::config::{AppConfig, COMPANION_PORT};
use crate::player_state::PlayerState;
use axum::{
    extract::{
        ws::{Message, WebSocketUpgrade},
        State,
    },
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::sync::Arc;
use std::sync::RwLock;
use tokio::sync::broadcast;
use tower_http::cors::CorsLayer;

#[derive(Clone)]
pub struct CompanionState {
    pub app: tauri::AppHandle,
    pub config: Arc<RwLock<AppConfig>>,
    pub player: Arc<RwLock<PlayerState>>,
    pub tx: broadcast::Sender<PlayerState>,
}

#[derive(Debug, Deserialize)]
pub struct CommandRequest {
    pub command: String,
    #[serde(default)]
    pub data: Option<serde_json::Value>,
}

fn authorized(
    config: &AppConfig,
    headers: &axum::http::HeaderMap,
    query_token: Option<&str>,
) -> bool {
    let tokens = &config.integrations.companion_server_auth_tokens;
    let tokens: Vec<&str> = tokens
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if tokens.is_empty() {
        return true;
    }
    let bearer = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let presented = bearer.or(query_token);
    match presented {
        Some(t) => tokens.iter().any(|valid| *valid == t),
        None => false,
    }
}

async fn state_handler(
    State(s): State<CompanionState>,
    headers: axum::http::HeaderMap,
) -> impl IntoResponse {
    let cfg = s.config.read().unwrap();
    if !authorized(&cfg, &headers, None) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({"error": "unauthenticated"})),
        )
            .into_response();
    }
    drop(cfg);
    let player = s.player.read().unwrap().clone();
    (StatusCode::OK, Json(player.to_api_v1())).into_response()
}

async fn command_handler(
    State(s): State<CompanionState>,
    headers: axum::http::HeaderMap,
    Json(req): Json<CommandRequest>,
) -> impl IntoResponse {
    let cfg = s.config.read().unwrap();
    if !authorized(&cfg, &headers, None) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({"error": "unauthenticated"})),
        )
            .into_response();
    }
    drop(cfg);
    match crate::execute_on_main(&s.app, &req.command, req.data.clone()) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": e})),
        )
            .into_response(),
    }
}

async fn realtime_handler(
    ws: WebSocketUpgrade,
    State(s): State<CompanionState>,
    headers: axum::http::HeaderMap,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    let cfg = s.config.read().unwrap();
    if !authorized(&cfg, &headers, q.get("token").map(|s| s.as_str())) {
        return (StatusCode::UNAUTHORIZED, "unauthenticated").into_response();
    }
    drop(cfg);
    let initial = s.player.read().unwrap().clone();
    let mut rx = s.tx.subscribe();
    ws.on_upgrade(move |socket| async move {
        let (mut sender, mut receiver) = socket.split();
        let _ = sender
            .send(Message::Text(initial.to_api_v1().to_string().into()))
            .await;
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    msg = rx.recv() => {
                        match msg {
                            Ok(state) => {
                                if sender.send(Message::Text(state.to_api_v1().to_string().into())).await.is_err() {
                                    break;
                                }
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(_) => break,
                        }
                    }
                    inbound = receiver.next() => {
                        match inbound {
                            Some(Ok(Message::Close(_))) | None => break,
                            _ => {}
                        }
                    }
                }
            }
        });
    })
    .into_response()
}

/// Запускает сервер в фоне. Ошибки бинда — только в лог.
pub fn spawn(state: CompanionState) {
    tokio::spawn(async move {
        // Упрощение v0.1: CORS разрешён всем (сервер локальный), токены
        // при этом всё равно проверяются в каждом обработчике.
        let app = Router::new()
            .route("/health", get(|| async { "ok" }))
            .route("/api/v1/state", get(state_handler))
            .route("/api/v1/command", post(command_handler))
            .route("/api/v1/realtime", get(realtime_handler))
            .layer(CorsLayer::permissive())
            .with_state(state);
        let addr = format!("0.0.0.0:{COMPANION_PORT}");
        let listener = match tokio::net::TcpListener::bind(&addr).await {
            Ok(l) => l,
            Err(e) => {
                eprintln!("[companion] не удалось занять порт {COMPANION_PORT}: {e}");
                return;
            }
        };
        eprintln!(
            "[companion] сервер слушает {addr} (/api/v1/state, /api/v1/command, /api/v1/realtime)"
        );
        if let Err(e) = axum::serve(listener, app).await {
            eprintln!("[companion] сервер остановлен: {e}");
        }
    });
}
