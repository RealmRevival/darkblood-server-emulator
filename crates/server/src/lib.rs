// SPDX-License-Identifier: AGPL-3.0-only
//! Dark Blood Online Rust server library (`darkblood-server`).

pub mod dispatch;
pub mod frontend;
pub mod game;
pub mod handlers;
pub mod headless;
pub mod state;

pub use frontend::{gm_bridge, relay, transport};

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use darkblood_assets::{GameData, ServerOptions};
use darkblood_crypto::RsaKey;
use darkblood_database::Database;
use tokio::net::TcpListener;
use tokio::{
    sync::watch,
    task::{JoinHandle, JoinSet},
};
use tracing::info;

use crate::gm_bridge::handle_gm_connection;
use crate::relay::RelayGroups;
use crate::state::ServerState;
use crate::transport::{ListenerRole, run_connection};

/// Configuration for launching a `darkblood-server` instance.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub host: String,
    pub game_port: u16,
    pub relay_port: u16,
    pub gm_port: Option<u16>,
    pub assets_dir: PathBuf,
    pub db_path: Option<PathBuf>,
    pub rsa_key_path: Option<PathBuf>,
    pub options_path: Option<PathBuf>,
}

/// Live running server handles and bound addresses (supports ephemeral port `0` for tests).
pub struct RunningServer {
    pub game_addr: SocketAddr,
    pub relay_addr: SocketAddr,
    pub gm_addr: Option<SocketAddr>,
    pub state: Arc<ServerState>,
    stop: watch::Sender<()>,
    supervisor: JoinHandle<()>,
}

impl RunningServer {
    /// Stop accepting and wait for connection cleanup before returning the ports.
    pub async fn shutdown(self) {
        self.stop.send_replace(());
        self.supervisor.await.expect("server supervisor panicked");
    }
}

/// Bind listeners and spawn the game, relay, and optional GM bridge loops.
pub async fn spawn_server(cfg: ServerConfig) -> Result<RunningServer, String> {
    let game_data = Arc::new(
        GameData::load(&cfg.assets_dir)
            .map_err(|e| format!("load assets {}: {e}", cfg.assets_dir.display()))?,
    );
    let db = match cfg.db_path {
        Some(ref p) => Database::open(p).map_err(|e| format!("open db {}: {e}", p.display()))?,
        None => Database::open_in_memory().map_err(|e| e.to_string())?,
    };
    let options = cfg
        .options_path
        .as_ref()
        .map(ServerOptions::load_ini)
        .unwrap_or_default();
    let rsa = match cfg.rsa_key_path {
        Some(ref p) => RsaKey::load_or_create(p, 1024).map_err(|e| e.to_string())?,
        None => RsaKey::generate(1024).map_err(|e| e.to_string())?,
    };

    let relay_listener = TcpListener::bind(format!("{}:{}", cfg.host, cfg.relay_port))
        .await
        .map_err(|e| format!("bind relay: {e}"))?;
    let relay_addr = relay_listener.local_addr().map_err(|e| e.to_string())?;

    let game_listener = TcpListener::bind(format!("{}:{}", cfg.host, cfg.game_port))
        .await
        .map_err(|e| format!("bind game: {e}"))?;
    let game_addr = game_listener.local_addr().map_err(|e| e.to_string())?;

    // Bind all requested sockets before any task can outlive a failed startup.
    let gm = match cfg.gm_port {
        Some(port) => Some(
            TcpListener::bind((cfg.host.as_str(), port))
                .await
                .map_err(|e| format!("bind gm bridge: {e}"))?,
        ),
        None => None,
    };
    let gm_addr = gm
        .as_ref()
        .map(TcpListener::local_addr)
        .transpose()
        .map_err(|e| e.to_string())?;
    let state = ServerState::new(db, game_data, options, rsa, relay_addr.port());
    let (stop, closing) = watch::channel(());
    let supervisor = tokio::spawn(supervise(
        game_listener,
        relay_listener,
        gm,
        state.clone(),
        closing,
    ));
    info!(%game_addr, %relay_addr, ?gm_addr, "darkblood-server listening");

    Ok(RunningServer {
        game_addr,
        relay_addr,
        gm_addr,
        state,
        stop,
        supervisor,
    })
}

async fn supervise(
    game: TcpListener,
    relay: TcpListener,
    gm: Option<TcpListener>,
    state: Arc<ServerState>,
    mut closing: watch::Receiver<()>,
) {
    let groups = Arc::new(RelayGroups::new());
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            _ = closing.changed() => break,
            Some(result) = connections.join_next() => {
                if let Err(error) = result {
                    tracing::warn!(%error, "session failed");
                }
            }
            result = game.accept() => match result {
                Ok((stream, peer)) => {
                    connections.spawn(run_connection(
                        stream, peer, ListenerRole::Game, state.clone(), None, closing.clone(),
                    ));
                }
                Err(error) => tracing::warn!(%error, "game accept failed"),
            },
            result = relay.accept() => match result {
                Ok((stream, peer)) => {
                    connections.spawn(run_connection(
                        stream, peer, ListenerRole::Relay, state.clone(), Some(groups.clone()), closing.clone(),
                    ));
                }
                Err(error) => tracing::warn!(%error, "relay accept failed"),
            },
            result = async { gm.as_ref().unwrap().accept().await }, if gm.is_some() => match result {
                Ok((stream, _)) => {
                    let mut stop = closing.clone();
                    let state = state.clone();
                    connections.spawn(async move {
                        tokio::select! {
                            _ = stop.changed() => {}
                            _ = handle_gm_connection(stream, state) => {}
                        }
                    });
                }
                Err(error) => tracing::warn!(%error, "GM accept failed"),
            }
        }
    }
    drop((game, relay, gm));
    if tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while connections.join_next().await.is_some() {}
    })
    .await
    .is_err()
    {
        tracing::warn!("closing stalled sessions");
        connections.shutdown().await;
    }
    let mut jobs = std::mem::take(&mut *state.jobs.lock());
    jobs.shutdown().await;
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use darkblood_protocol::messages::{arena, dungeon, inventory, lobby, mail, quests, social};
    use darkblood_protocol::types::layer_net_id;
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpStream;

    use super::*;
    use crate::headless::HeadlessClient;

    async fn start_test_server() -> RunningServer {
        let assets_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let srv = spawn_server(ServerConfig {
            host: "127.0.0.1".to_owned(),
            game_port: 0,
            relay_port: 0,
            gm_port: Some(0),
            assets_dir,
            db_path: None,
            rsa_key_path: None,
            options_path: None,
        })
        .await
        .unwrap();
        srv.state.options.write().gm_mode = true;
        srv
    }

    async fn login_and_create(
        client: &mut HeadlessClient,
        account: &str,
        char_name: &str,
        char_class: u8,
    ) -> i64 {
        // Expect 2 eE_ACCEPT_NOT
        let accept = client.recv_opcode(2).await.unwrap();
        assert_eq!(accept.opcode, 2);

        // Send 5386 auth with DBACC:<account>;
        let ticket = format!("DBACC:{account};");
        client
            .send_event(handlers::lobby::OPCODE_AUTH_REQ, ticket.as_bytes(), 1)
            .await
            .unwrap();
        let welcome = client
            .recv_opcode(lobby::AuthenticateGameUserAck::OPCODE)
            .await
            .unwrap();
        let ack = lobby::AuthenticateGameUserAck::from_bytes(&welcome.body).unwrap();
        assert_eq!(ack.result, 0);
        assert_eq!(ack.account, account);

        // Create character
        let create_req = lobby::CreateCharacterReq {
            char_class,
            name: char_name.to_owned(),
            ..Default::default()
        };
        client
            .send_event(lobby::CreateCharacterReq::OPCODE, &create_req.to_bytes(), 2)
            .await
            .unwrap();
        let created = client
            .recv_opcode(lobby::CreateCharacterAck::OPCODE)
            .await
            .unwrap();
        let c_ack = lobby::CreateCharacterAck::from_bytes(&created.body).unwrap();
        assert_eq!(c_ack.result, 0);
        assert_eq!(c_ack.character.name, char_name);
        c_ack.character.char_id as i64
    }

    #[tokio::test]
    async fn full_vertical_slice_two_clients_town_dungeon_arena_mail_and_gm() {
        let srv = start_test_server().await;

        // Connect two headless clients over real TCP + ProudNet RSA/AES handshake
        let mut c1 = HeadlessClient::connect(srv.game_addr).await.unwrap();
        let mut c2 = HeadlessClient::connect(srv.game_addr).await.unwrap();

        let id1 = login_and_create(&mut c1, "Player1", "WarriorOne", 0).await;
        let id2 = login_and_create(&mut c2, "Player2", "MageTwo", 3).await;

        // Select both characters
        for (client, cid) in [(&mut c1, id1), (&mut c2, id2)] {
            let sel = lobby::SelectCharacterReq {
                char_id: cid as u64,
                ..Default::default()
            };
            client
                .send_event(lobby::SelectCharacterReq::OPCODE, &sel.to_bytes(), 3)
                .await
                .unwrap();
            let sel_ev = client
                .recv_opcode(lobby::SelectCharacterAck::OPCODE)
                .await
                .unwrap();
            let sel_ack = lobby::SelectCharacterAck::from_bytes(&sel_ev.body).unwrap();
            assert_eq!(sel_ack.result, 0);
            assert!(!sel_ack.items.is_empty(), "starter gear present");
            // Town loaded (5124): peers are announced from now on.
            client
                .send_event(handlers::life::OPCODE_GTARGET_LIST_REQ, &[], 4)
                .await
                .unwrap();
            client
                .recv_opcode(darkblood_protocol::messages::system::GTargetListAck::OPCODE)
                .await
                .unwrap();
        }

        // Clear tutorial for c1
        let tut = quests::ClearTutorialReq {
            completed: true,
            ..Default::default()
        };
        c1.send_event(quests::ClearTutorialReq::OPCODE, &tut.to_bytes(), 4)
            .await
            .unwrap();
        let tut_ev = c1
            .recv_opcode(quests::ClearTutorialAck::OPCODE)
            .await
            .unwrap();
        assert_eq!(
            quests::ClearTutorialAck::from_bytes(&tut_ev.body)
                .unwrap()
                .result,
            0
        );

        // Both join town (Act1, layer 0) and see each other via 5027 JoinLayerNot
        let join = lobby::JoinLayerReq {
            layer_net_id: layer_net_id("Act1", 0),
            ..Default::default()
        };
        c1.send_event(lobby::JoinLayerReq::OPCODE, &join.to_bytes(), 5)
            .await
            .unwrap();
        c1.recv_opcode(handlers::square::OPCODE_JOIN_LAYER_ACK)
            .await
            .unwrap();

        c2.send_event(lobby::JoinLayerReq::OPCODE, &join.to_bytes(), 6)
            .await
            .unwrap();
        c2.recv_opcode(handlers::square::OPCODE_JOIN_LAYER_ACK)
            .await
            .unwrap();
        let peer_not = c1.recv_opcode(lobby::JoinLayerNot::OPCODE).await.unwrap();
        let peer_msg = lobby::JoinLayerNot::from_bytes(&peer_not.body).unwrap();
        assert_eq!(peer_msg.players[0].name, "MageTwo");

        // GM bridge test: grant 5000 AR to WarriorOne
        let mut gm_stream = TcpStream::connect(srv.gm_addr.unwrap()).await.unwrap();
        let gm_body = r#"{"player":"WarriorOne","command":"gold 5000"}"#;
        let gm_req = format!(
            "POST /api/gm/command HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{gm_body}",
            gm_body.len()
        );
        gm_stream.write_all(gm_req.as_bytes()).await.unwrap();
        let mut gm_resp = String::new();
        tokio::io::AsyncReadExt::read_to_string(&mut gm_stream, &mut gm_resp)
            .await
            .unwrap();
        assert!(gm_resp.contains("AR is now 5000"), "gm output: {gm_resp}");

        // Send mail with 1000 AR from WarriorOne to MageTwo (atomic)
        let send_mail = mail::PostSendReq {
            recipient: "MageTwo".to_owned(),
            title: "Hello".to_owned(),
            gold: 1000,
            ..Default::default()
        };
        c1.send_event(mail::PostSendReq::OPCODE, &send_mail.to_bytes(), 7)
            .await
            .unwrap();
        let mail_ev = c1.recv_opcode(mail::PostSendAck::OPCODE).await.unwrap();
        assert_eq!(
            mail::PostSendAck::from_bytes(&mail_ev.body)
                .unwrap()
                .remain_gold,
            4000
        );

        // Quickslot assign
        let qs = inventory::AssignQuickslotReq {
            slot_type: 1,
            slot_num: 0,
            ref_id: 410,
            ref_uid: -1,
            ..Default::default()
        };
        c1.send_event(inventory::AssignQuickslotReq::OPCODE, &qs.to_bytes(), 8)
            .await
            .unwrap();
        let qs_ev = c1
            .recv_opcode(inventory::AssignQuickslotAck::OPCODE)
            .await
            .unwrap();
        assert_eq!(
            inventory::AssignQuickslotAck::from_bytes(&qs_ev.body)
                .unwrap()
                .ref_id,
            410
        );

        // Friend add
        let add_f = social::FriendListAddReq {
            char_name: "MageTwo".to_owned(),
            ..Default::default()
        };
        c1.send_event(social::FriendListAddReq::OPCODE, &add_f.to_bytes(), 9)
            .await
            .unwrap();
        let f_ev = c1
            .recv_opcode(social::FriendListAddAck::OPCODE)
            .await
            .unwrap();
        assert_eq!(
            social::FriendListAddAck::from_bytes(&f_ev.body)
                .unwrap()
                .friend
                .name,
            "MageTwo"
        );

        // Shared dungeon room: c1 creates, c2 joins, start, pick reward (broadcast to c2)
        c1.send_event(
            dungeon::CreateRoomReq::OPCODE,
            &dungeon::CreateRoomReq::default().to_bytes(),
            10,
        )
        .await
        .unwrap();
        let cr_ev = c1
            .recv_opcode(dungeon::CreateRoomAck::OPCODE)
            .await
            .unwrap();
        let room_id = dungeon::CreateRoomAck::from_bytes(&cr_ev.body)
            .unwrap()
            .room
            .room_id;

        let jr = dungeon::JoinRoomReq {
            room_id,
            ..Default::default()
        };
        c2.send_event(dungeon::JoinRoomReq::OPCODE, &jr.to_bytes(), 11)
            .await
            .unwrap();
        assert_eq!(
            dungeon::JoinRoomAck::from_bytes(
                &c2.recv_opcode(dungeon::JoinRoomAck::OPCODE)
                    .await
                    .unwrap()
                    .body
            )
            .unwrap()
            .result,
            0
        );

        let start = dungeon::StartGameReq {
            map_code: "Act1_G1_A10".to_owned(),
            ..Default::default()
        };
        c1.send_event(dungeon::StartGameReq::OPCODE, &start.to_bytes(), 12)
            .await
            .unwrap();
        let s1 = dungeon::StartGameAck::from_bytes(
            &c1.recv_opcode(dungeon::StartGameAck::OPCODE)
                .await
                .unwrap()
                .body,
        )
        .unwrap();
        let s2 = dungeon::StartGameAck::from_bytes(
            &c2.recv_opcode(dungeon::StartGameAck::OPCODE)
                .await
                .unwrap()
                .body,
        )
        .unwrap();
        assert_eq!(s1.player_count, 2);
        assert_eq!(s1.rand_seed, s2.rand_seed);

        // Arena finish game updates Elo; the ladder lists players past 10 placement games.
        {
            let mut ch = srv.state.db.get_character(id1).unwrap().unwrap();
            ch.league_arena.win_count = 9;
            srv.state.db.save_character(&ch).unwrap();
        }
        c1.send_event(arena::ArenaFinishGameReq::OPCODE, &[], 13)
            .await
            .unwrap();
        c1.recv_opcode(arena::ArenaFinishGameNot::OPCODE)
            .await
            .unwrap();
        c1.send_event(
            arena::LeagueSeasonArenaGetRankReq::OPCODE,
            &arena::LeagueSeasonArenaGetRankReq::default().to_bytes(),
            14,
        )
        .await
        .unwrap();
        let rank_ev = c1
            .recv_opcode(arena::LeagueSeasonArenaGetRankAck::OPCODE)
            .await
            .unwrap();
        let rank_ack = arena::LeagueSeasonArenaGetRankAck::from_bytes(&rank_ev.body).unwrap();
        assert_eq!(rank_ack.ranks[0].char_name, "WarriorOne");
        assert_eq!(rank_ack.ranks[0].rating, 1316);
        assert_eq!(rank_ack.ranks[0].wins, 10);

        // Relay P2P group test
        let mut r1 = HeadlessClient::connect(srv.relay_addr).await.unwrap();
        let mut r2 = HeadlessClient::connect(srv.relay_addr).await.unwrap();
        for (rc, cid) in [(&mut r1, id1), (&mut r2, id2)] {
            let mut rmi = Vec::with_capacity(31);
            rmi.push(0x01);
            rmi.extend_from_slice(&relay::RMI_JOIN_GROUP.to_le_bytes());
            rmi.extend_from_slice(&0u32.to_le_bytes()); // kind=0 (town)
            rmi.extend_from_slice(&1i64.to_le_bytes()); // scope
            rmi.extend_from_slice(&0i64.to_le_bytes()); // layer
            rmi.extend_from_slice(&cid.to_le_bytes());
            rc.send_raw_payload(&rmi).await.unwrap();
        }
        // r1 receives JoinGroupACK (3001)
        let ack1 = r1.recv_payload().await.unwrap();
        assert_eq!(ack1[0], 0x01);
        assert_eq!(
            u16::from_le_bytes([ack1[1], ack1[2]]),
            relay::RMI_JOIN_GROUP_ACK
        );

        srv.shutdown().await;
    }
}
