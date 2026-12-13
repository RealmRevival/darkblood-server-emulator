// SPDX-License-Identifier: AGPL-3.0-only
//! ProudNet TCP transport loop: handshake, AES/RSA session crypto, ping/pong, and event dispatch.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use darkblood_crypto::{Aes, envelope_decrypt};
use darkblood_protocol::jser::parse_event;
use darkblood_protocol::proudnet::{
    FAST_KEY_BITS, ProtocolError, connection_success, frame, pop_frame, read_scalar, scalar,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

use crate::dispatch::dispatch_event;
use crate::relay::{RELIABLE_RELAY1, RelayGroups, UNRELIABLE_RELAY1};
use crate::state::{ServerState, SessionHandle};

const AES_KEY_BITS: i32 = 128;

/// Seed of the instance GUID check tail.
const GUID_SEED: u64 = 0x3f1d_844c_e3b8_a3cf;

/// Eight-byte check tail over `head`.
fn check_tail(seed: u64, head: &[u8]) -> [u8; 8] {
    let mut h = seed;
    for &b in head {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h.to_le_bytes()
}

/// Server instance GUID sent in `0x0b`: eight random bytes and their check tail.
pub fn instance_guid() -> [u8; 16] {
    let mut guid = [0u8; 16];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut guid[..8]);
    let tail = check_tail(GUID_SEED, &guid[..8]);
    guid[8..].copy_from_slice(&tail);
    guid
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListenerRole {
    Game,
    Relay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HandshakeState {
    New,
    Keys,
    Request,
    Connected,
}

/// Per-connection game session state.
pub struct GameSession {
    pub handle: SessionHandle,
    pub account: Option<String>,
    pub account_uid: i64,
    /// Set by a valid `5386`; other events are dropped until then.
    pub authenticated: bool,
    pub char_id: Option<i64>,
    /// Channel square id from `5028 JoinSquareReq`.
    pub square_id: u32,
    pub client_port: u16,
    /// GM `alldrop` (`5115`): every drop group drops in this session's runs.
    pub gm_all_drop: bool,
    /// War flag selected by `2422 ActiveWarFlagReq`.
    pub active_war_flag: u32,
    /// Arena room/square/team the session joined.
    pub arena: crate::state::ArenaSession,
    /// The server banner was shown on the first town load.
    pub greeted: bool,
}

impl GameSession {
    pub fn new(handle: SessionHandle, client_port: u16) -> Self {
        Self {
            handle,
            account: None,
            account_uid: 0,
            authenticated: false,
            char_id: None,
            square_id: 1,
            client_port,
            gm_all_drop: false,
            active_war_flag: 0,
            arena: crate::state::ArenaSession::default(),
            greeted: false,
        }
    }

    /// Account name (the default offline account before authentication).
    pub fn account_name(&self) -> &str {
        self.account.as_deref().unwrap_or(DEFAULT_ACCOUNT)
    }

    /// Reply to the current request with a typed message.
    pub fn reply<M: darkblood_protocol::Message>(&self, msg: &M, correlation: u64) {
        self.handle.reply(msg, correlation);
    }

    /// Send an unsolicited typed message.
    pub fn send<M: darkblood_protocol::Message>(&self, msg: &M) {
        self.handle.send(msg);
    }
}

/// Account used when the ticket carries none.
pub const DEFAULT_ACCOUNT: &str = "OfflinePlayer";

pub fn server_settings() -> Vec<u8> {
    let mut out = Vec::with_capacity(48);
    out.push(0u8); // +00 fallback method
    out.extend_from_slice(&0x10000i32.to_le_bytes()); // +04
    out.extend_from_slice(&0x10000i32.to_le_bytes()); // +08
    out.extend_from_slice(&60000i32.to_le_bytes()); // +0C
    out.push(2u8); // +10 direct-P2P start condition
    out.extend_from_slice(&0x7fff_ffffi32.to_le_bytes()); // +14 over-send threshold
    out.push(1u8); // +18 Nagle
    out.extend_from_slice(&AES_KEY_BITS.to_le_bytes()); // +1C
    out.extend_from_slice(&(FAST_KEY_BITS as i32).to_le_bytes()); // +20
    out.extend_from_slice(&[0, 1, 0, 0]); // +24..+27
    out.extend_from_slice(&[1, 0, 0]); // +2C..+2E
    out.extend_from_slice(&0i32.to_le_bytes()); // +28
    out
}

fn read_blob(data: &[u8], offset: usize) -> Result<(&[u8], usize), ProtocolError> {
    let Some((size, start)) = read_scalar(data, offset)? else {
        return Err(ProtocolError::InvalidFrameLength(-1));
    };
    if size < 0 || start + size as usize > data.len() {
        return Err(ProtocolError::InvalidFrameLength(size));
    }
    Ok((&data[start..start + size as usize], start + size as usize))
}

pub async fn run_connection(
    stream: TcpStream,
    peer: SocketAddr,
    role: ListenerRole,
    state: Arc<ServerState>,
    relay: Option<Arc<RelayGroups>>,
    mut closing: tokio::sync::watch::Receiver<()>,
) {
    let _ = stream.set_nodelay(true);
    let (mut reader, mut writer) = stream.into_split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let host_id = state.alloc_host_id();
    let handle = SessionHandle { host_id, tx };

    let write_task = async move {
        while let Some(bytes) = rx.recv().await {
            // An empty frame is the kick signal (`SessionHandle::close`).
            if bytes.is_empty() || writer.write_all(&bytes).await.is_err() {
                break;
            }
        }
        let _ = writer.shutdown().await;
    };
    tokio::pin!(write_task);

    let mut hs = HandshakeState::New;
    let mut aes: Option<Aes> = None;
    let mut game_session =
        (role == ListenerRole::Game).then(|| GameSession::new(handle.clone(), peer.port()));
    let start_time = Instant::now();
    let mut buf = Vec::with_capacity(8192);
    let mut tmp = [0u8; 65536];

    debug!(%peer, host_id, ?role, "client connected");

    let mut timers = tokio::time::interval(std::time::Duration::from_secs(5));
    timers.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    timers.tick().await;

    loop {
        let read = tokio::select! {
                   _=closing.changed()=>break,
        _=&mut write_task=>break,
        r = reader.read(&mut tmp) => r,
                   _ = timers.tick() => {
                       if let Some(sess) = game_session.as_mut() {
                           crate::handlers::tick_timers(&state, sess);
                       }
                       continue;
                   }
               };
        let n = match read {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break,
        };
        buf.extend_from_slice(&tmp[..n]);

        let mut close = false;
        loop {
            let payload = match pop_frame(&mut buf) {
                Ok(Some(p)) => p,
                Ok(None) => break,
                Err(e) => {
                    warn!(%peer, error = %e, "ProudNet frame error");
                    close = true;
                    break;
                }
            };
            if payload.is_empty() {
                continue;
            }
            let kind = payload[0];
            match (kind, hs) {
                (0x30, HandshakeState::New) => {
                    if payload.len() != 5
                        || u32::from_le_bytes(payload[1..5].try_into().expect("4")) != 0x4000_000f
                    {
                        warn!(%peer, "unsupported transport report");
                        close = true;
                        break;
                    }
                    let Ok(pub_der) = state.rsa.public_der() else {
                        close = true;
                        break;
                    };
                    let settings = server_settings();
                    let mut out = Vec::with_capacity(2 + settings.len() + 5 + pub_der.len());
                    out.push(0x05);
                    out.push(0x00);
                    out.extend_from_slice(&settings);
                    out.extend_from_slice(&scalar(pub_der.len() as i64));
                    out.extend_from_slice(&pub_der);
                    handle.send_payload(&out);
                    hs = HandshakeState::Keys;
                }
                (0x06, HandshakeState::Keys) => {
                    let Ok((session_cipher, off)) = read_blob(&payload, 1) else {
                        close = true;
                        break;
                    };
                    let Ok((fast_cipher, end)) = read_blob(&payload, off) else {
                        close = true;
                        break;
                    };
                    if end != payload.len() {
                        close = true;
                        break;
                    }
                    let Ok(session_key) = state.rsa.oaep_decrypt(session_cipher, "") else {
                        warn!(%peer, "RSA-OAEP session key decrypt failed");
                        close = true;
                        break;
                    };
                    let Ok(cipher) = Aes::new(&session_key) else {
                        close = true;
                        break;
                    };
                    if envelope_decrypt(&cipher, fast_cipher).is_err() {
                        warn!(%peer, "fast key envelope decrypt failed");
                        close = true;
                        break;
                    }
                    aes = Some(cipher);
                    handle.send_payload(&[0x07]);
                    hs = HandshakeState::Request;
                }
                (0x08, HandshakeState::Request) => {
                    let peer_ip = peer.ip().to_string();
                    let ok_payload =
                        connection_success(host_id, &state.guid, &peer_ip, peer.port());
                    handle.send_payload(&ok_payload);
                    hs = HandshakeState::Connected;
                    if role == ListenerRole::Game {
                        // Send 2 eE_ACCEPT_NOT so the client initiates 5386 auth.
                        handle.send_event(2, &[], 0);
                        info!(%peer, host_id, "game session connected");
                    }
                }
                (_, s) if s != HandshakeState::Connected => {
                    warn!(%peer, kind, ?s, "unexpected message before handshake complete");
                    close = true;
                    break;
                }
                (0x1c, HandshakeState::Connected) if payload.len() == 13 => {
                    let mut pong = Vec::with_capacity(17);
                    pong.push(0x1e);
                    pong.extend_from_slice(&payload[1..9]);
                    let ms = start_time.elapsed().as_millis() as u64;
                    pong.extend_from_slice(&ms.to_le_bytes());
                    handle.send_payload(&pong);
                }
                (0x1d, HandshakeState::Connected) if payload.len() == 1 => {
                    handle.send_payload(&[0x1f]);
                }
                (0x26, HandshakeState::Connected) => {
                    // ProudNet reliable AES wrapper: [0x26, mode: u8, scalar_len + ciphertext].
                    // Decrypted plaintext starts with a u16 LE encryption counter, followed by
                    // the inner ProudNet message (e.g. 0x02 user message or 0x01 RMI).
                    if payload.len() < 2 {
                        warn!(%peer, len = payload.len(), "truncated 0x26 encrypted frame");
                        continue;
                    }
                    let Some(ref cipher) = aes else {
                        warn!(%peer, "received 0x26 before AES key exchange");
                        continue;
                    };
                    match read_blob(&payload, 2) {
                        Ok((enc_blob, _)) => match envelope_decrypt(cipher, enc_blob) {
                            Ok(plain) if plain.len() >= 2 => {
                                handle_decrypted_payload(
                                    &plain[2..],
                                    &state,
                                    &handle,
                                    game_session.as_mut(),
                                    relay.as_deref(),
                                );
                            }
                            Ok(plain) => {
                                warn!(%peer, len = plain.len(), "decrypted 0x26 payload too short for counter");
                            }
                            Err(e) => {
                                warn!(%peer, error = %e, "AES envelope_decrypt failed on 0x26");
                            }
                        },
                        Err(e) => {
                            warn!(%peer, error = %e, "invalid blob in 0x26 encrypted frame");
                        }
                    }
                }
                (0x27, HandshakeState::Connected) => {
                    debug!(%peer, len = payload.len(), "unhandled fast-encrypted 0x27 frame");
                }
                (RELIABLE_RELAY1 | UNRELIABLE_RELAY1, HandshakeState::Connected) => {
                    if let Some(ref rg) = relay {
                        rg.forward(host_id, &payload);
                    }
                }
                (0x02 | 0x03, HandshakeState::Connected) => {
                    handle_user_message(&payload[1..], &state, game_session.as_mut());
                }
                (0x01, HandshakeState::Connected) => {
                    handle_rmi(&payload[1..], &state, &handle, relay.as_deref());
                }
                _ => {
                    debug!(%peer, kind, len = payload.len(), "unhandled ProudNet control");
                }
            }
        }
        if close {
            break;
        }
    }

    // Cleanup on disconnect
    if let Some(ref rg) = relay {
        rg.leave(host_id);
    }
    if let Some(sess) = game_session.as_mut() {
        crate::handlers::on_disconnect(&state, sess);
    }

    debug!(%peer, host_id, "client disconnected");
}

fn handle_decrypted_payload(
    inner: &[u8],
    state: &Arc<ServerState>,
    handle: &SessionHandle,
    game_session: Option<&mut GameSession>,
    relay: Option<&RelayGroups>,
) {
    if inner.is_empty() {
        return;
    }
    match inner[0] {
        RELIABLE_RELAY1 | UNRELIABLE_RELAY1 => {
            if let Some(groups) = relay {
                groups.forward(handle.host_id, inner);
            }
        }
        0x02 | 0x03 => handle_user_message(&inner[1..], state, game_session),
        0x01 => handle_rmi(&inner[1..], state, handle, relay),
        _ => {}
    }
}

fn handle_user_message(
    data: &[u8],
    state: &Arc<ServerState>,
    game_session: Option<&mut GameSession>,
) {
    let Some(sess) = game_session else {
        return;
    };
    let Ok(ev) = parse_event(data, true) else {
        warn!("malformed JEvent dropped");
        return;
    };
    dispatch_event(state, sess, ev.opcode, ev.correlation, &ev.body);
}

fn handle_rmi(
    data: &[u8],
    state: &Arc<ServerState>,
    handle: &SessionHandle,
    relay: Option<&RelayGroups>,
) {
    if data.len() < 2 {
        return;
    }
    let rmi_id = u16::from_le_bytes([data[0], data[1]]);
    if let Some(rg) = relay {
        let _ = rg.handle_rmi(state, handle, rmi_id, &data[2..]);
    }
}

/// Build a ProudNet frame directly from raw payload (re-export helper).
pub fn encode_frame(payload: &[u8]) -> Result<Vec<u8>, ProtocolError> {
    frame(payload)
}
