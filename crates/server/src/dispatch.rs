// SPDX-License-Identifier: AGPL-3.0-only
//! Typed opcode dispatcher routing incoming `JEvent`s to domain handlers.

use std::sync::Arc;

use tracing::debug;

use crate::handlers;
use crate::state::ServerState;
use crate::transport::GameSession;

/// A domain router: handles `opcode` and returns `true`, or returns `false`.
pub type Route = fn(&ServerState, &mut GameSession, u32, u64, &[u8]) -> bool;

pub fn dispatch_event(
    state: &Arc<ServerState>,
    sess: &mut GameSession,
    opcode: u32,
    corr: u64,
    body: &[u8],
) {
    let _scope = emu_telemetry::scope!("session.dispatch");
    if !sess.authenticated && opcode != handlers::lobby::OPCODE_AUTH_REQ {
        debug!(opcode, "event before authentication dropped");
        return;
    }
    let routes: [Route; 15] = [
        handlers::lobby::frontend::route,
        handlers::lobby::square::route,
        handlers::dungeon::route,
        handlers::social::route,
        handlers::mail::route,
        handlers::pets::route,
        handlers::inventory::route,
        handlers::life::route,
        handlers::guild::route,
        handlers::skills::route,
        handlers::quests::route,
        handlers::commerce::trade::route,
        handlers::commerce::route,
        handlers::arena::route,
        handlers::gm::route,
    ];
    if routes.iter().any(|r| r(state, sess, opcode, corr, body)) {
        return;
    }
    // Like the Python dispatcher: unknown opcodes are logged and get no reply.
    if opcode != 0 {
        let name = state.game_data.opcodes.name(opcode).unwrap_or("UNKNOWN");
        debug!(opcode, name, len = body.len(), "unhandled opcode");
    }
}
