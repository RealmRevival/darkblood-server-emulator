// SPDX-License-Identifier: AGPL-3.0-only
//! Dark Blood Online custom launcher, built on the shared emu-launcher kit.
//! It replaces `tools/launcher/launcher.py` step by step; both read the same
//! `darkblood_options.ini` and option schema.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod client;
mod config;
mod gm;
mod ui;

use client::win;
use config::{paths, settings};

use client::{ClientState, Clients};
use emu_launcher_core::{
    Brand, ClientLauncher, LaunchRequest, changelog::CommitEntry, probe, process::ManagedProcess,
};
use emu_launcher_ui::{
    GmConsole, GmConsoleEvent, OptionsEvent, OptionsPanel, TextInput, TextInputEvent, Theme, shell,
};
use gpui::{prelude::*, *};
use paths::Paths;
use settings::{Schema, Settings};
use std::{env, process::Command, time::Duration};

const CHANGELOG_LIMIT: usize = 400;
const COMMITS_PER_PAGE: usize = 15;
const PROBE_TIMEOUT: Duration = Duration::from_millis(800);

/// The Dark Blood palette: the kit's neutral darks with a crimson accent.
fn darkblood_theme() -> Theme {
    Theme {
        accent: 0xC82333,
        accent_hover: 0xE02F40,
        on_accent: 0xFFFFFF,
        ..Theme::default()
    }
}

fn darkblood_brand() -> Brand {
    Brand {
        title: "DARK BLOOD ONLINE".into(),
        subtitle: "OFFLINE SERVER EMULATOR  \u{2022}  CUSTOM LAUNCHER".into(),
        window_title: "Dark Blood Online \u{2014} Custom Launcher".into(),
        play_label: "PLAY DARK BLOOD".into(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    News,
    Patches,
    Gm,
}

struct Inputs {
    host: Entity<TextInput>,
    port: Entity<TextInput>,
    relay_port: Entity<TextInput>,
    account: Entity<TextInput>,
}

struct Launcher {
    brand: Brand,
    paths: Paths,
    schema: Schema,
    settings: Settings,
    inputs: Inputs,
    options: Entity<OptionsPanel>,
    gm: Entity<GmConsole>,
    tab: Tab,
    message: String,
    clients: Clients,
    running_clients: usize,
    launching: bool,
    building: bool,
    local_server: Option<ManagedProcess>,
    game_latency: Option<Duration>,
    relay_latency: Option<Duration>,
    players: Vec<gm::OnlinePlayer>,
    all_quests: Vec<String>,
    client_state: ClientState,
    branch: String,
    commits: Vec<CommitEntry>,
    changelog_scroll: ScrollHandle,
    page: usize,
    available_update: Option<emu_launcher_core::update::Release>,
    updating: bool,
    _subscriptions: Vec<Subscription>,
}

fn port_input(cx: &mut Context<Launcher>, port: u16) -> Entity<TextInput> {
    cx.new(|cx| {
        TextInput::new(cx, port.to_string())
            .accept(|c| c.is_ascii_digit())
            .max_len(5)
    })
}

impl Launcher {
    fn new(paths: Paths, schema: Schema, settings: Settings, cx: &mut Context<Self>) -> Self {
        let host = cx.new(|cx| TextInput::new(cx, settings.host.clone()).max_len(253));
        let port = port_input(cx, settings.port);
        let relay_port = port_input(cx, settings.relay_port);
        let account = cx.new(|cx| TextInput::new(cx, settings.account.clone()).max_len(32));
        let options = cx.new(|cx| {
            OptionsPanel::new(
                cx,
                "MODULAR PATCHES  (CLIENT HOOKS + SERVER OPTIONS)",
                schema.categories.clone(),
                schema.specs.clone(),
                settings.options.clone(),
            )
            .note(
                "Client patches apply when a client starts; server options are read by the server.",
            )
        });
        let catalog = gm::load_catalog(&paths.gm_doc);
        let all_quests = catalog
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case("%questclear"))
            .and_then(|c| c.params.first())
            .and_then(|p| match &p.kind {
                emu_launcher_core::gm::ParamKind::Choice(list) => Some(list.clone()),
                _ => None,
            })
            .unwrap_or_default();
        let gm = cx.new(|cx| {
            GmConsole::new(
                cx,
                catalog,
                "Sent to the targeted client or server GM bridge (127.0.0.1:9402).",
                paths.gm_pins.clone(),
            )
        });
        let subscriptions = vec![
            cx.subscribe(&options, |view, panel, event, cx| {
                if matches!(event, OptionsEvent::Changed) {
                    view.settings.options = panel.read(cx).values();
                    if view.tab == Tab::Gm && !view.settings.gm_enabled(&view.schema) {
                        view.tab = Tab::News;
                    }
                    cx.notify();
                }
            }),
            cx.subscribe(&gm, |view, _, event, cx| match event {
                GmConsoleEvent::Send { commands, target } => {
                    view.run_gm(commands.clone(), target.clone(), cx)
                }
                GmConsoleEvent::RefreshTargets => view.probe_now(cx),
            }),
            cx.subscribe(&host, |view, input, event, cx| {
                if matches!(event, TextInputEvent::Changed) {
                    view.settings.host = input.read(cx).text().trim().to_string();
                }
            }),
            cx.subscribe(&port, |view, input, event, cx| {
                if matches!(event, TextInputEvent::Changed)
                    && let Ok(port) = input.read(cx).text().parse::<u16>()
                {
                    view.settings.port = port;
                }
            }),
            cx.subscribe(&relay_port, |view, input, event, cx| {
                if matches!(event, TextInputEvent::Changed)
                    && let Ok(port) = input.read(cx).text().parse::<u16>()
                {
                    view.settings.relay_port = port;
                }
            }),
            cx.subscribe(&account, |view, input, event, cx| {
                if matches!(event, TextInputEvent::Changed) {
                    view.settings.account = input.read(cx).text().trim().to_string();
                }
            }),
        ];
        let client_state = client::client_state(&paths);
        let mut view = Self {
            brand: darkblood_brand(),
            clients: Clients::new(paths.clone()),
            paths,
            schema,
            settings,
            inputs: Inputs {
                host,
                port,
                relay_port,
                account,
            },
            options,
            gm,
            tab: Tab::News,
            message: String::new(),
            running_clients: 0,
            launching: false,
            building: false,
            local_server: None,
            game_latency: None,
            relay_latency: None,
            players: Vec::new(),
            all_quests,
            client_state,
            branch: String::new(),
            commits: Vec::new(),
            changelog_scroll: ScrollHandle::new(),
            page: 0,
            available_update: None,
            updating: false,
            _subscriptions: subscriptions,
        };
        view.refresh_changelog(cx);
        view.poll(cx);
        emu_launcher_core::update::remove_leftovers(
            &view.paths.root,
            &["data", "research", "logs"],
        );
        view
    }

    fn check_or_install_update(&mut self, cx: &mut Context<Self>) {
        if self.updating {
            return;
        }
        if let Some(release) = self.available_update.clone() {
            self.updating = true;
            self.message = format!("Downloading {}...", release.tag);
            cx.notify();
            let root = self.paths.root.clone();
            let source = update_source();
            let executor = cx.background_executor().clone();
            cx.spawn(async move |view, cx| {
                let result = executor
                    .spawn(async move {
                        let kind = emu_launcher_core::update::install_kind(&root);
                        let staging = root.join(".update_staging");
                        let pkg = emu_launcher_core::update::download_verified(
                            &source,
                            &release,
                            kind,
                            &staging,
                            |_, _| {},
                        )?;
                        match kind {
                            // The setup program replaces the files and reopens the launcher.
                            emu_launcher_core::update::InstallKind::Installer => {
                                emu_launcher_core::update::run_installer(&pkg)?;
                                Ok::<(String, bool), std::io::Error>((
                                    format!("Installing {}...", release.tag),
                                    true,
                                ))
                            }
                            // Replaced files were renamed to *.old; the new launcher removes them.
                            emu_launcher_core::update::InstallKind::Portable => {
                                emu_launcher_core::update::apply_portable(
                                    &pkg,
                                    &root,
                                    &["data", "research", "logs"],
                                )?;
                                let restarted = emu_launcher_core::update::restart().is_ok();
                                let msg = if restarted {
                                    format!("Updated to {}. Restarting...", release.tag)
                                } else {
                                    format!(
                                        "Updated to {}. Restart the launcher to use the new build.",
                                        release.tag
                                    )
                                };
                                Ok((msg, restarted))
                            }
                        }
                    })
                    .await;
                let _ = view.update(cx, |view, cx| {
                    view.updating = false;
                    match result {
                        Ok((msg, quit)) => {
                            view.available_update = None;
                            view.message = msg;
                            if quit {
                                // Stop the server this launcher started: its files are replaced.
                                view.shutdown_children();
                                cx.quit();
                            }
                        }
                        Err(err) => {
                            view.message = format!("Update install failed: {err}");
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
            return;
        }

        self.message = "Checking GitHub Releases for updates...".into();
        cx.notify();
        let source = update_source();
        let current = emu_launcher_core::update::Version::parse(env!("CARGO_PKG_VERSION"))
            .unwrap_or_else(|_| emu_launcher_core::update::Version::new(0, 1, 0));
        let executor = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            let result = executor
                .spawn(async move { emu_launcher_core::update::latest(&source, &current) })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.message = match result {
                    Ok(Some(rel)) => {
                        let msg =
                            format!("Update available: {} — click Install to download.", rel.tag);
                        view.available_update = Some(rel);
                        msg
                    }
                    Ok(None) => format!("Up to date (v{}).", env!("CARGO_PKG_VERSION")),
                    Err(err) => format!("Update check failed: {err}"),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn export_diagnostics(&mut self, cx: &mut Context<Self>) {
        let paths = self.paths.clone();
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let stage_dir = paths.root.join("logs").join(format!("diagnostics-{ts}"));
        let zip_path = paths
            .root
            .join("logs")
            .join(format!("darkblood_diagnostics_{ts}.zip"));
        let result = (|| -> std::io::Result<(usize, std::path::PathBuf)> {
            std::fs::create_dir_all(&stage_dir)?;
            let mut copied = 0usize;
            for src in [&paths.options_ini, &paths.server_log] {
                if src.is_file()
                    && let Some(name) = src.file_name()
                {
                    std::fs::copy(src, stage_dir.join(name))?;
                    copied += 1;
                }
            }
            if let Ok(entries) = std::fs::read_dir(&paths.client_dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if p.is_file() && (name.starts_with("hook_log") || name == "handler_map.txt") {
                        std::fs::copy(&p, stage_dir.join(name))?;
                        copied += 1;
                    }
                }
            }
            let mut zip_cmd = Command::new("powershell");
            zip_cmd.args([
                "-NoProfile",
                "-Command",
                &format!(
                    "Compress-Archive -Path '{}\\*' -DestinationPath '{}' -Force",
                    stage_dir.display(),
                    zip_path.display()
                ),
            ]);
            emu_launcher_core::process::hide_console(&mut zip_cmd);
            let zipped =
                zip_cmd.status().map(|s| s.success()).unwrap_or(false) && zip_path.is_file();
            if zipped {
                let _ = std::fs::remove_dir_all(&stage_dir);
                Ok((copied, zip_path))
            } else {
                Ok((copied, stage_dir))
            }
        })();
        self.message = match result {
            Ok((n, dest)) => format!(
                "Exported {n} diagnostic file(s) to {}.",
                paths.display(&dest)
            ),
            Err(err) => format!("Diagnostics export failed: {err}"),
        };
        cx.notify();
    }

    fn validate(&self) -> Result<(), String> {
        let host = &self.settings.host;
        if host.is_empty() || host.chars().any(char::is_whitespace) {
            return Err("Server IP/host must be a non-empty hostname or IPv4 address.".into());
        }
        if self.settings.port == 0 || self.settings.relay_port == 0 {
            return Err("Ports must be between 1 and 65535.".into());
        }
        Ok(())
    }

    fn save_config(&mut self, cx: &mut Context<Self>) -> bool {
        let result = self.validate().and_then(|()| {
            self.settings
                .save(&self.paths, &self.schema)
                .map_err(|e| e.to_string())
        });
        let saved = result.is_ok();
        self.message = match result {
            Ok(()) => format!("Saved {}", self.paths.display(&self.paths.options_ini)),
            Err(error) => error,
        };
        cx.notify();
        saved
    }

    fn launch(&mut self, cx: &mut Context<Self>) {
        if self.launching || !self.save_config(cx) {
            return;
        }
        let accounts = self.settings.accounts();
        let request = LaunchRequest {
            client_exe: self.paths.client_exe.clone(),
            host: self.settings.host.clone(),
            port: self.settings.port,
            accounts: accounts.clone(),
            args: Vec::new(),
        };
        self.launching = true;
        self.message = format!(
            "Launching {} client(s) as {}...",
            accounts.len(),
            accounts.join(", ")
        );
        cx.notify();
        let mut clients = self.clients.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            let result = executor
                .spawn(async move { clients.launch(&request) })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.launching = false;
                view.message = match result {
                    Ok(ids) => {
                        let launched: Vec<String> = accounts
                            .iter()
                            .zip(&ids)
                            .map(|(account, pid)| format!("{account} (PID {pid})"))
                            .collect();
                        format!("Launched: {}", launched.join(", "))
                    }
                    Err(error) => format!("Launch failed: {error}"),
                };
                view.running_clients = view.clients.running();
                cx.notify();
            });
        })
        .detach();
    }

    fn build_hook(&mut self, cx: &mut Context<Self>) {
        if self.building {
            return;
        }
        self.building = true;
        self.message = "Building modular steam_api.dll...".into();
        cx.notify();
        let paths = self.paths.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            let result = executor
                .spawn(async move { client::build_and_deploy_hook(&paths) })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.building = false;
                view.message = result.unwrap_or_else(|error| error.to_string());
                view.client_state = client::client_state(&view.paths);
                cx.notify();
            });
        })
        .detach();
    }

    fn setup_client(&mut self, cx: &mut Context<Self>) {
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select DarkBlood.exe (Steam build 1.6.5#0)".into()),
        });
        let paths = self.paths.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            let Ok(Ok(Some(chosen))) = selection.await else {
                return;
            };
            let Some(exe) = chosen.into_iter().next() else {
                return;
            };
            let _ = view.update(cx, |view, cx| {
                view.message = "Staging the client folder and verifying SHA-256...".into();
                cx.notify();
            });
            let staging = paths.clone();
            let result = executor
                .spawn(async move { client::stage_client(&staging, &exe) })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.message = match result {
                    Ok(()) => format!("Client staged in {}", paths.display(&paths.client_dir)),
                    Err(error) => format!("Client setup failed: {error}"),
                };
                view.client_state = client::client_state(&view.paths);
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_local_server(&mut self, cx: &mut Context<Self>) {
        if let Some(mut server) = self.local_server.take() {
            self.message = match server.kill() {
                Ok(()) => "Local server stopped.".into(),
                Err(error) => format!("Could not stop the server: {error}"),
            };
            cx.notify();
            return;
        }
        if self.game_latency.is_some()
            && matches!(self.settings.host.as_str(), "127.0.0.1" | "localhost")
        {
            self.message = format!(
                "A server is already listening on 127.0.0.1:{}.",
                self.settings.port
            );
            cx.notify();
            return;
        }
        let Some(exe) = find_rust_server_exe(&self.paths.root) else {
            self.message =
                "darkblood-server.exe not found; build it with `cargo build --release -p darkblood-server`."
                    .into();
            cx.notify();
            return;
        };
        let label = exe.display().to_string();
        let mut command = Command::new(&exe);
        command
            .args([
                "--host",
                &self.settings.host,
                "--port",
                &self.settings.port.to_string(),
                "--relay-port",
                &self.settings.relay_port.to_string(),
            ])
            .current_dir(&self.paths.root);
        self.message = match ManagedProcess::spawn(command, &self.paths.server_log) {
            Ok(server) => {
                let text = format!(
                    "Local server started ({label}, PID {}); output in {}.",
                    server.id(),
                    self.paths.display(&self.paths.server_log)
                );
                self.local_server = Some(server);
                text
            }
            Err(error) => format!("Could not start {label}: {error}"),
        };
        cx.notify();
    }

    fn refresh_changelog(&mut self, cx: &mut Context<Self>) {
        let root = self.paths.root.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            let (branch, commits) = executor
                .spawn(async move {
                    emu_launcher_core::changelog::load_changelog(&root, CHANGELOG_LIMIT)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.branch = branch;
                view.commits = commits;
                view.page = 0;
                cx.notify();
            });
        })
        .detach();
    }

    fn probe_summary(&self) -> String {
        format!(
            "Game :{} {}  |  Relay :{} {}",
            self.settings.port,
            probe::describe(self.game_latency),
            self.settings.relay_port,
            probe::describe(self.relay_latency)
        )
    }

    fn apply_probe(
        &mut self,
        game: Option<Duration>,
        relay: Option<Duration>,
        status: Option<gm::ServerStatus>,
        cx: &mut Context<Self>,
    ) {
        self.game_latency = game;
        self.relay_latency = relay;
        self.players = status.map(|s| s.players).unwrap_or_default();
        let names = self.players.iter().map(|p| p.name.clone()).collect();
        let (active, completed) = self
            .players
            .first()
            .map(|p| (p.active_quests.clone(), p.completed_quests.clone()))
            .unwrap_or_default();
        let clear_choices =
            gm::format_live_quest_choices(&active, &completed, &self.all_quests, false);
        let cancel_choices =
            gm::format_live_quest_choices(&active, &completed, &self.all_quests, true);
        self.gm.update(cx, |gm, cx| {
            gm.set_targets(names, cx);
            gm.set_param_choices("%questclear", "quest_id", clear_choices, cx);
            gm.set_param_choices("%questcancel", "quest_id", cancel_choices, cx);
        });
    }

    fn probe_now(&mut self, cx: &mut Context<Self>) {
        let host = self.settings.host.clone();
        let (port, relay) = (self.settings.port, self.settings.relay_port);
        let executor = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            let (game, relay, status) = executor
                .spawn(async move {
                    (
                        probe::tcp_latency(&host, port, PROBE_TIMEOUT),
                        probe::tcp_latency(&host, relay, PROBE_TIMEOUT),
                        gm::status().ok(),
                    )
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.apply_probe(game, relay, status, cx);
                view.message = format!("Probe complete: {}", view.probe_summary());
                cx.notify();
            });
        })
        .detach();
    }

    fn run_gm(&mut self, commands: Vec<String>, target: Option<String>, cx: &mut Context<Self>) {
        let executor = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            for command in commands {
                let target = target.clone();
                let reply = executor
                    .spawn(async move { gm::run(&command, target.as_deref()) })
                    .await;
                let ok = reply.ok;
                let updated = view.update(cx, |view, cx| {
                    view.message = reply.message.clone();
                    view.gm
                        .update(cx, |gm, cx| gm.push_output(reply.message, reply.ok, cx));
                    cx.notify();
                });
                if updated.is_err() || !ok {
                    break;
                }
            }
        })
        .detach();
    }

    fn shutdown_children(&mut self) {
        if let Some(mut server) = self.local_server.take() {
            let _ = server.kill();
        }
        let _ = self.clients.stop_all();
    }

    fn poll(&self, cx: &mut Context<Self>) {
        let executor = cx.background_executor().clone();
        cx.spawn(async move |view, cx| {
            loop {
                let Ok((host, port, relay)) = view.read_with(cx, |view, _| {
                    let s = &view.settings;
                    (s.host.clone(), s.port, s.relay_port)
                }) else {
                    break;
                };
                let (game, relay, status) = executor
                    .spawn(async move {
                        (
                            probe::tcp_latency(&host, port, PROBE_TIMEOUT),
                            probe::tcp_latency(&host, relay, PROBE_TIMEOUT),
                            gm::status().ok(),
                        )
                    })
                    .await;
                let updated = view.update(cx, |view, cx| {
                    view.apply_probe(game, relay, status, cx);
                    view.running_clients = view.clients.running();
                    if let Some(server) = &mut view.local_server
                        && let Ok(Some(exit)) = server.exit_status()
                    {
                        view.local_server = None;
                        view.message = format!(
                            "The local server exited ({exit}). See {}.",
                            view.paths.display(&view.paths.server_log)
                        );
                    }
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
                executor.timer(Duration::from_secs(2)).await;
            }
        })
        .detach();
    }
}

impl Drop for Launcher {
    fn drop(&mut self) {
        self.shutdown_children();
    }
}

/// Releases this launcher updates from. `tools/release/package.ps1` names the portable
/// package `DarkBlood-Emulator-<version>-windows-x64-portable.zip` to match.
fn update_source() -> emu_launcher_core::update::UpdateSource {
    emu_launcher_core::update::UpdateSource {
        repository: "RealmRevival/darkblood-server-emulator".into(),
        package: "DarkBlood-Emulator".into(),
        prereleases: true,
    }
}

fn find_rust_server_exe(root: &std::path::Path) -> Option<std::path::PathBuf> {
    let exe_name = if cfg!(windows) {
        "darkblood-server.exe"
    } else {
        "darkblood-server"
    };
    let mut candidates = Vec::new();
    if let Ok(cur) = env::current_exe()
        && let Some(dir) = cur.parent()
    {
        candidates.push(dir.join(exe_name));
    }
    candidates.push(root.join("target/release").join(exe_name));
    candidates.push(root.join("target/debug").join(exe_name));
    candidates.into_iter().find(|p| p.is_file())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let paths = Paths::discover()?;
    let schema = Schema::load(&paths)?;
    let settings = Settings::load(&paths, &schema)?;
    Application::new().run(move |cx: &mut App| {
        emu_launcher_ui::init(cx, darkblood_theme());
        let bounds = Bounds::centered(None, size(px(1000.), px(660.)), cx);
        let icon_path = paths.icon.clone();
        let win_title = darkblood_brand().window_title.clone();
        let handle = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(880.), px(580.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some(win_title.clone().into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |_, cx| cx.new(move |cx| Launcher::new(paths, schema, settings, cx)),
            )
            .expect("open launcher window");
        let launcher_entity = handle.entity(cx).ok();
        cx.on_window_closed(move |cx| {
            if cx.windows().is_empty() {
                if let Some(ref entity) = launcher_entity {
                    entity.update(cx, |launcher, _| launcher.shutdown_children());
                }
                cx.quit();
            }
        })
        .detach();
        shell::apply_window_icon(&icon_path, &win_title);
        cx.activate(true);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use emu_launcher_core::update::{InstallKind, Version, package_name};

    #[test]
    fn update_package_matches_the_release_script() {
        let version = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
        assert_eq!(
            package_name(&super::update_source(), &version, InstallKind::Portable),
            format!(
                "DarkBlood-Emulator-{}-windows-x64-portable.zip",
                env!("CARGO_PKG_VERSION")
            )
        );
        let script = include_str!("../../../tools/release/package.ps1");
        assert!(script.contains("$package = \"DarkBlood-Emulator-$version-windows-x64-portable\""));
        assert!(script.contains("SHA256SUMS.txt"));
    }
}
