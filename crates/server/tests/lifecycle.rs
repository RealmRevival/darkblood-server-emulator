// SPDX-License-Identifier: AGPL-3.0-only

use darkblood_server::{ServerConfig, spawn_server};
use std::{net::TcpListener, path::Path, time::Duration};
use tokio::net::TcpStream;

fn config() -> ServerConfig {
    ServerConfig {
        host: "127.0.0.1".into(),
        game_port: 0,
        relay_port: 0,
        gm_port: Some(0),
        assets_dir: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"),
        db_path: None,
        rsa_key_path: None,
        options_path: None,
    }
}

#[tokio::test]
async fn failed_gm_bind_leaves_no_listeners() {
    let reserve = || TcpListener::bind("127.0.0.1:0").unwrap();
    let game = reserve();
    let relay = reserve();
    let gm = reserve();
    let a = game.local_addr().unwrap();
    let b = relay.local_addr().unwrap();
    let cfg = ServerConfig {
        game_port: a.port(),
        relay_port: b.port(),
        gm_port: Some(gm.local_addr().unwrap().port()),
        ..config()
    };
    drop((game, relay));
    assert!(spawn_server(cfg).await.err().unwrap().contains("gm bridge"));
    let _game = TcpListener::bind(a).unwrap();
    let _relay = TcpListener::bind(b).unwrap();
}

#[tokio::test]
async fn shutdown_releases_active_sessions_and_all_ports() {
    let srv = spawn_server(config()).await.unwrap();
    let cfg = ServerConfig {
        game_port: srv.game_addr.port(),
        relay_port: srv.relay_addr.port(),
        gm_port: Some(srv.gm_addr.unwrap().port()),
        ..config()
    };
    let weak = std::sync::Arc::downgrade(&srv.state);
    let mut sockets = Vec::new();
    for addr in [
        srv.game_addr,
        srv.game_addr,
        srv.relay_addr,
        srv.gm_addr.unwrap(),
    ] {
        sockets.push(TcpStream::connect(addr).await.unwrap());
    }
    tokio::task::yield_now().await;
    tokio::time::timeout(Duration::from_secs(2), srv.shutdown())
        .await
        .unwrap();
    assert!(weak.upgrade().is_none());
    drop(sockets);
    spawn_server(cfg).await.unwrap().shutdown().await;
}
