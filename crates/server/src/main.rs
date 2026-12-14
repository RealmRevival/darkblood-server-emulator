// SPDX-License-Identifier: AGPL-3.0-only
//! Standalone `darkblood-server` binary (game `:9400`, relay `:9401`, GM bridge `:9402`).

use std::env;
use std::path::PathBuf;

use darkblood_server::{ServerConfig, spawn_server};
use tracing::info;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let mut host = "127.0.0.1".to_owned();
    let mut game_port: u16 = 9400;
    let mut relay_port: u16 = 9401;
    let mut gm_port: Option<u16> = Some(9402);
    let mut assets_dir = PathBuf::from("assets");
    let mut db_path = PathBuf::from("data/darkblood.db");
    let mut rsa_key_path = PathBuf::from("data/rsa_pkcs1.der");
    let mut options_path = PathBuf::from("research/client/darkblood_options.ini");
    let mut managed = false;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--host" => {
                if let Some(v) = args.next() {
                    host = v;
                }
            }
            "--port" | "--game-port" => {
                if let Some(v) = args.next()
                    && let Ok(p) = v.parse()
                {
                    game_port = p;
                }
            }
            "--relay-port" => {
                if let Some(v) = args.next()
                    && let Ok(p) = v.parse()
                {
                    relay_port = p;
                }
            }
            "--gm-port" => {
                if let Some(v) = args.next() {
                    gm_port = v.parse().ok().filter(|&p| p > 0);
                }
            }
            "--assets" => {
                if let Some(v) = args.next() {
                    assets_dir = PathBuf::from(v);
                }
            }
            "--db" => {
                if let Some(v) = args.next() {
                    db_path = PathBuf::from(v);
                }
            }
            "--rsa-key" => {
                if let Some(v) = args.next() {
                    rsa_key_path = PathBuf::from(v);
                }
            }
            "--options" => {
                if let Some(v) = args.next() {
                    options_path = PathBuf::from(v);
                }
            }
            "--managed" => {
                managed = true;
            }
            _ => {}
        }
    }

    let profile = emu_telemetry::enable_from_env("DARKBLOOD_PROFILE_PATH");
    let srv = spawn_server(ServerConfig {
        host,
        game_port,
        relay_port,
        gm_port,
        assets_dir,
        db_path: Some(db_path),
        rsa_key_path: Some(rsa_key_path),
        options_path: Some(options_path),
    })
    .await?;

    info!(
        "Dark Blood Rust server ready — game={}, relay={}, gm={:?} (Ctrl+C to stop)",
        srv.game_addr, srv.relay_addr, srv.gm_addr
    );

    emu_runtime::shutdown(managed).await;
    info!("Shutting down darkblood-server...");
    srv.shutdown().await;
    if let Some(path) = profile {
        emu_telemetry::write_csv(&path)?;
        eprint!("{}", emu_telemetry::report());
    }
    Ok(())
}
