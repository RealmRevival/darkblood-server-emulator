// SPDX-License-Identifier: AGPL-3.0-only
//! Shared server state, world presence, party/dungeon/arena/trade/stall registries.

pub mod economy;
pub mod rooms;

pub use economy::{PersonalStall, RepurchaseEntry, StallItem};
pub use rooms::{ActiveDuel, ArenaRoom, DungeonRoom, DungeonRun};

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering};

use darkblood_assets::{GameData, ServerOptions};
use darkblood_crypto::RsaKey;
use darkblood_database::Database;
use darkblood_protocol::jser::event;
use darkblood_protocol::proudnet::frame;
use parking_lot::{Mutex, RwLock};
use tokio::sync::mpsc;

/// Handle for sending frames to an active game session from another task.
#[derive(Clone, Debug)]
pub struct SessionHandle {
    pub host_id: u32,
    pub tx: mpsc::UnboundedSender<Vec<u8>>,
}

impl SessionHandle {
    /// Close the connection after the frames already queued (GM kick).
    pub fn close(&self) {
        let _ = self.tx.send(Vec::new());
    }

    /// Send a raw ProudNet payload (framed automatically).
    pub fn send_payload(&self, payload: &[u8]) {
        if let Ok(wire) = frame(payload) {
            let _ = self.tx.send(wire);
        }
    }

    /// Reply to a request with a typed message (`correlation` from the request).
    pub fn reply<M: darkblood_protocol::Message>(&self, msg: &M, correlation: u64) {
        self.send_event(M::OPCODE, &msg.to_bytes(), correlation);
    }

    /// Reply with a message layout the client reads under another opcode.
    pub fn reply_as<M: darkblood_protocol::Message>(&self, opcode: u32, msg: &M, correlation: u64) {
        self.send_event(opcode, &msg.to_bytes(), correlation);
    }

    /// Send an unsolicited typed message (correlation `0`).
    pub fn send<M: darkblood_protocol::Message>(&self, msg: &M) {
        self.send_event(M::OPCODE, &msg.to_bytes(), 0);
    }

    /// Send a `JEvent` wrapped in ProudNet user message type `0x02`.
    pub fn send_event(&self, opcode: u32, body: &[u8], correlation: u64) {
        let ev = event(opcode, body, correlation, false);
        let mut payload = Vec::with_capacity(1 + ev.len());
        payload.push(0x02);
        payload.extend_from_slice(&ev);
        self.send_payload(&payload);
    }
}

/// A connected character in the game world (`WorldPlayer`).
#[derive(Clone, Debug)]
pub struct OnlinePlayer {
    pub char_id: i64,
    pub account: String,
    pub name: String,
    pub char_class: u8,
    pub level: u16,
    /// Channel square id from `5028 JoinSquareReq`.
    pub square_id: u32,
    /// Town layer (`nJoinLayerNetID`).
    pub layer_id: u64,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// Set from `2006` until the client can show town peers (`2131`, fallback `5124`).
    pub loading: bool,
    pub client_port: u16,
    pub handle: SessionHandle,
}

/// Arena room, channel and team a session joined.
#[derive(Clone, Debug, Default)]
pub struct ArenaSession {
    pub room_id: Option<i64>,
    pub square_id: Option<i64>,
    pub team_id: Option<i64>,
}

/// Process-wide shared state for a `darkblood-server` instance.
pub struct ServerState {
    pub(crate) jobs: Mutex<tokio::task::JoinSet<()>>,
    me: std::sync::Weak<ServerState>,
    pub db: Database,
    pub game_data: Arc<GameData>,
    pub options: RwLock<ServerOptions>,
    pub rsa: RsaKey,
    pub guid: [u8; 16],
    pub relay_port: u16,
    next_host_id: AtomicU32,
    next_uid: AtomicI64,
    next_room_id: AtomicI64,
    pub online: RwLock<HashMap<i64, OnlinePlayer>>,
    pub parties: Mutex<crate::game::party::PartyManager>,
    pub dungeon_rooms: Mutex<HashMap<i64, DungeonRoom>>,
    pub char_room: Mutex<HashMap<i64, i64>>,
    pub duels: Mutex<HashMap<i64, ActiveDuel>>,
    pub arena_rooms: Mutex<HashMap<i64, ArenaRoom>>,
    pub arena_teams: Mutex<HashMap<i64, darkblood_protocol::messages::arena::ArenaTeamInfo>>,
    /// Arena room, team and duel id counters.
    pub arena_ids: AtomicI64,
    pub stalls: Mutex<HashMap<i64, PersonalStall>>,
    /// Items sold to NPCs per character, in sale order (key: repurchase uid).
    pub repurchase: Mutex<HashMap<i64, Vec<(i64, RepurchaseEntry)>>>,
    /// Broker price history per item hash.
    pub broker_prices: Mutex<HashMap<u32, Vec<i64>>>,
    /// Town GTarget states (gathering nodes).
    pub life_targets: Mutex<crate::game::life_targets::LifeTargetState>,
    /// Current fishing cast loop per character (cast id); a stale loop stops itself.
    pub fishing: Mutex<HashMap<i64, u64>>,
    next_cast: AtomicU64,
    /// Roulette jackpot pool (AR); 20% of quest gold and spins feed it.
    pub roulette_jackpot: AtomicI64,
    pub trades: Mutex<crate::handlers::commerce::trade::Trades>,
    /// Per-character dungeon run state (`DungeonHandlers` attributes in the reference server).
    pub runs: Mutex<HashMap<i64, DungeonRun>>,
}

impl ServerState {
    pub fn new(
        db: Database,
        game_data: Arc<GameData>,
        options: ServerOptions,
        rsa: RsaKey,
        relay_port: u16,
    ) -> Arc<Self> {
        let guid = crate::transport::instance_guid();
        Arc::new_cyclic(|me| Self {
            me: me.clone(),
            jobs: Mutex::default(),
            db,
            game_data,
            options: RwLock::new(options),
            rsa,
            guid,
            relay_port,
            next_host_id: AtomicU32::new(10),
            next_uid: AtomicI64::new(1000),
            next_room_id: AtomicI64::new(1),
            online: RwLock::new(HashMap::new()),
            parties: Mutex::new(crate::game::party::PartyManager::default()),
            dungeon_rooms: Mutex::new(HashMap::new()),
            char_room: Mutex::new(HashMap::new()),
            duels: Mutex::new(HashMap::new()),
            arena_rooms: Mutex::new(HashMap::new()),
            arena_teams: Mutex::new(HashMap::new()),
            arena_ids: AtomicI64::new(1),
            stalls: Mutex::new(HashMap::new()),
            repurchase: Mutex::new(HashMap::new()),
            broker_prices: Mutex::new(HashMap::new()),
            life_targets: Mutex::new(Default::default()),
            fishing: Mutex::new(HashMap::new()),
            next_cast: AtomicU64::new(1),
            roulette_jackpot: AtomicI64::new(1_000_000),
            trades: Mutex::new(Default::default()),
            runs: Mutex::new(HashMap::new()),
        })
    }

    /// The owning `Arc` (for spawned tasks).
    pub fn arc(&self) -> Arc<ServerState> {
        self.me.upgrade().expect("server state alive")
    }

    pub fn alloc_cast_id(&self) -> u64 {
        self.next_cast.fetch_add(1, Ordering::Relaxed)
    }

    pub fn alloc_host_id(&self) -> u32 {
        self.next_host_id.fetch_add(1, Ordering::Relaxed)
    }

    /// Server-wide dungeon room ids (`room_ids` in the reference server, from 1).
    pub fn alloc_room_id(&self) -> i64 {
        self.next_room_id.fetch_add(1, Ordering::Relaxed)
    }

    pub fn alloc_uid(&self) -> i64 {
        self.next_uid.fetch_add(1, Ordering::Relaxed)
    }

    /// Whether the character is inside a dungeon run.
    pub fn in_dungeon(&self, char_id: i64) -> bool {
        self.runs.lock().get(&char_id).is_some_and(|r| r.in_dungeon)
    }

    /// Run `f` on the character's dungeon run state (created on first use).
    pub fn with_run<R>(&self, char_id: i64, f: impl FnOnce(&mut DungeonRun) -> R) -> R {
        f(self.runs.lock().entry(char_id).or_default())
    }

    /// Online players in channel `square_id`, optionally only on `layer_id`.
    pub fn players_in_square(&self, square_id: u32, layer_id: Option<u64>) -> Vec<OnlinePlayer> {
        self.online
            .read()
            .values()
            .filter(|p| p.square_id == square_id && layer_id.is_none_or(|l| p.layer_id == l))
            .cloned()
            .collect()
    }

    /// Online player whose name matches `name` (case-insensitive, NULs and spaces trimmed).
    pub fn find_player_by_name(&self, name: &str) -> Option<OnlinePlayer> {
        let wanted = name.trim_matches(char::from(0)).trim().to_lowercase();
        if wanted.is_empty() {
            return None;
        }
        self.online
            .read()
            .values()
            .find(|p| p.name.to_lowercase() == wanted)
            .cloned()
    }

    pub fn online_player(&self, char_id: i64) -> Option<OnlinePlayer> {
        self.online.read().get(&char_id).cloned()
    }

    /// Send an event to a specific online character by ID.
    pub fn send_to_char(&self, char_id: i64, opcode: u32, body: &[u8]) -> bool {
        if let Some(p) = self.online.read().get(&char_id) {
            p.handle.send_event(opcode, body, 0);
            true
        } else {
            false
        }
    }

    /// Send a typed message to an online character; returns whether it was online.
    pub fn send_msg_to<M: darkblood_protocol::Message>(&self, char_id: i64, msg: &M) -> bool {
        self.send_to_char(char_id, M::OPCODE, &msg.to_bytes())
    }

    /// Broadcast to the players of a channel (optionally one layer), skipping loading players.
    pub fn broadcast_square(
        &self,
        square_id: u32,
        layer_id: Option<u64>,
        opcode: u32,
        body: &[u8],
        exclude: Option<i64>,
    ) {
        for p in self.players_in_square(square_id, layer_id) {
            if Some(p.char_id) != exclude && !p.loading {
                p.handle.send_event(opcode, body, 0);
            }
        }
    }

    /// Typed [`Self::broadcast_square`].
    pub fn broadcast_square_msg<M: darkblood_protocol::Message>(
        &self,
        square_id: u32,
        layer_id: Option<u64>,
        msg: &M,
        exclude: Option<i64>,
    ) {
        self.broadcast_square(square_id, layer_id, M::OPCODE, &msg.to_bytes(), exclude);
    }

    /// Relay scope (channel square id) of an online character, `1` when offline.
    pub fn square_id_for_char(&self, char_id: i64) -> i64 {
        self.online
            .read()
            .get(&char_id)
            .map_or(1, |p| i64::from(p.square_id))
    }
}
