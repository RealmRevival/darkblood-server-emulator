// SPDX-License-Identifier: AGPL-3.0-only
//! Local HTTP JSON GM command bridge (`:9402`) compatible with `emu-launcher-core::gm_bridge`.
//!
//! Endpoints:
//! - `GET /api/status` -> `{"server": "DarkBlood", "players": [{"name", "char_id", "level", "client_port"}], "live_commands": [...]}`
//! - `POST /api/gm/command` with `{"player", "char_id"?, "command"}` -> `{"ok": true/false, "message": "..."}`

use std::sync::Arc;

use emu_gm_bridge::{GmCommandReply, GmCommandRequest};
use serde::Serialize;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use crate::handlers::gm::bridge::{LIVE_COMMANDS, execute_gm_command};
use crate::state::ServerState;

#[derive(Serialize)]
struct BridgePlayer {
    name: String,
    char_id: i64,
    level: i32,
    client_port: u16,
    active_quests: Vec<String>,
    completed_quests: Vec<String>,
}

#[derive(Serialize)]
struct StatusResponse {
    server: &'static str,
    players: Vec<BridgePlayer>,
    live_commands: Vec<&'static str>,
}

async fn write_http_json(
    write_half: &mut tokio::net::tcp::OwnedWriteHalf,
    status: &str,
    body: &str,
) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = write_half.write_all(response.as_bytes()).await;
    let _ = write_half.flush().await;
}

pub async fn handle_gm_connection(stream: TcpStream, state: Arc<ServerState>) {
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);

    let mut request_line = String::new();
    if reader.read_line(&mut request_line).await.unwrap_or(0) == 0 {
        return;
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");

    let mut content_length: usize = 0;
    let mut header_line = String::new();
    loop {
        header_line.clear();
        let n = reader.read_line(&mut header_line).await.unwrap_or(0);
        if n == 0 || header_line == "\r\n" || header_line == "\n" {
            break;
        }
        if let Some((k, v)) = header_line.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            content_length = v.trim().parse().unwrap_or(0);
        }
    }

    let mut body_bytes = vec![0u8; content_length.min(64 * 1024)];
    if !body_bytes.is_empty() && reader.read_exact(&mut body_bytes).await.is_err() {
        return;
    }

    let players: Vec<BridgePlayer> = state
        .online
        .read()
        .values()
        .map(|p| {
            let (active_quests, completed_quests) = state
                .db
                .get_character(p.char_id)
                .ok()
                .flatten()
                .map(|ch| {
                    let resolve = |h: u32| -> String {
                        state
                            .game_data
                            .quests
                            .quests
                            .get(&h)
                            .map(|q| q.quest_id.clone())
                            .unwrap_or_else(|| format!("0x{h:08x}"))
                    };
                    let mut active: Vec<String> =
                        ch.active_quests.keys().map(|&h| resolve(h)).collect();
                    active.sort();
                    let mut done: Vec<String> =
                        ch.completed_quests.iter().map(|&h| resolve(h)).collect();
                    done.sort();
                    (active, done)
                })
                .unwrap_or_default();
            BridgePlayer {
                name: p.name.clone(),
                char_id: p.char_id,
                level: i32::from(p.level),
                client_port: p.client_port,
                active_quests,
                completed_quests,
            }
        })
        .collect();

    match (method, path) {
        ("GET", "/api/status") => {
            let resp = StatusResponse {
                server: "DarkBlood",
                players,
                live_commands: LIVE_COMMANDS.to_vec(),
            };
            if let Ok(json) = serde_json::to_string(&resp) {
                write_http_json(&mut write_half, "200 OK", &json).await;
            }
        }
        ("POST", "/api/gm/command") => {
            match serde_json::from_slice::<GmCommandRequest>(&body_bytes) {
                Ok(req) => {
                    let target = if let Some(cid) = req.char_id {
                        players
                            .iter()
                            .find(|p| p.char_id == cid)
                            .map(|p| p.name.clone())
                            .unwrap_or(req.player)
                    } else {
                        req.player
                    };
                    let (ok, message) = execute_gm_command(&state, &target, &req.command);
                    if let Ok(json) = serde_json::to_string(&GmCommandReply { ok, message }) {
                        write_http_json(&mut write_half, "200 OK", &json).await;
                    }
                }
                Err(e) => {
                    if let Ok(json) = serde_json::to_string(&GmCommandReply::err(format!(
                        "Invalid JSON body: {e}"
                    ))) {
                        write_http_json(&mut write_half, "400 Bad Request", &json).await;
                    }
                }
            }
        }
        _ => {
            if let Ok(json) =
                serde_json::to_string(&GmCommandReply::err(format!("Not found: {method} {path}")))
            {
                write_http_json(&mut write_half, "404 Not Found", &json).await;
            }
        }
    }
}
