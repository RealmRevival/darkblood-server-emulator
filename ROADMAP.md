# Roadmap — Dark Blood Offline Server Emulator

- [x] Pinned emu-reporting for playtest pagination and datasheet coverage. Summary output matched all existing register pages on isolated copies. Game data and labels remain local.

- [x] Added repository-wide CODEOWNERS coverage for maintainer review of pull requests to main.

- [x] Retired the Python launcher screenshots. The install guide now explains when the Rust launcher applies client patches and server options.

- [x] RealmRevival now hosts the project and shared libraries. Keep the old GitHub namespace unused so installed launchers can follow redirects.

- [x] Run cargo run --release --locked -p darkblood-assets --example load_bench for 11 warm samples or use the perf PR label. The median excludes destruction.

- [x] Release checks run independently before packaging. Manual builds default to artifacts and version tag pushes still publish.

- [x] CI now gates parallel Windows tests, Clippy and Linux code generation on formatting and aggregates CI result.

- [x] Set DARKBLOOD_PROFILE_PATH to a CSV path to measure dispatch and write a report on Ctrl+C.

- [x] The pinned emu-assets parser checks TSV widths and keeps source line numbers. Game schemas stay local.

- [x] Lifecycle tests use emu-testkit for loopback reservations, release checks and deadlines.

- [x] The pinned emu-runtime crate handles listener rollback and a five-second session grace period.

- [x] The launcher validates option categories, keys, sections, ranges and presets. A round-trip test reads the resulting INI with the Rust server parser. Direct startup still requires explicit GM enablement.

- [x] darkblood-codegen --check covers generated messages and docs/SERVER_ROUTES.md. The 391 declared request arms include 17 ignored, seven default replies and one marked partial. This is static coverage.

- [x] The 73 gameplay tables declare ordered columns, numeric fields and key widths in assets/src/tables.rs. The verifier rejects malformed AP values, duplicate levels and short rows while allowing repeated starter equipment owners.

- [x] Await RunningServer shutdown before reusing ports. Lifecycle tests cover failed GM binding and restart with two game clients, relay and GM sockets.

- [x] Generate GitHub release notes with one bullet per change, grouped commit history and package checksums.

The catalog separates 3,749 monsters from 923 AI profiles. Guild learning checks 119 ranks. Siege teams and officers persist. GM tests cover breach and capture. The town relay now forwards decrypted movement frames and handles character changes. Verify desktop behavior separately.

Two headless sessions verify contested loot, host handover and reconnect to town. All 54 achievement groups with named prerequisites resolve transitively. The 37 title rewards derive from saved achievements. Verify title display and relay movement on desktop.

[Datasheet coverage](docs/DATASHEETS.md) tracks every gameplay TSV and dictionary load sections, including repeated calls. Run --check after regeneration. Unmatched headers and test names are review leads. Only manual checkboxes record client passes.

## Implementation and client checks

| System | Implemented | Desktop evidence still needed |
|---|---|---|
| Fishing | Cast loop, permit expiry, boost consumption | Permit renewal, expiry and bonus catch |
| Shared dungeons | Two headless sessions, kill deduplication, contested pickup, host handover, town reconnect, party results | Desktop clients and relay routing |
| Citadel | Round prizes, clear times, weekly seasons, rank mail | Box display, rollover, party delivery |
| Equipment | Costume gem sockets and magic enchants | Effect, removal and persistence |
| Mounts | Dye storage and updates | Recolor and reconnect |


The [playtest register](docs/manual/README.md) links each indexed name to the checklist and shows passes per name for quests, classes, skills and dungeons. The coverage report counts named and unresolved candidates separately from tester results. Summary refresh preserves the last source report.

Citadel round rewards use 770 weighted entries across five maps and seven level bands. The server interprets regular counts as cumulative, box type 0 as regular and 1 as completion. Active runs pay sequential round differences once per character. The 5346 item vector is populated, but the display map remains empty. Verify the panel, party delivery and box timing on desktop.

Citadel now checks round numbers against the ten reward rows before ranking a clear. The asset loader also validates four Explore durations and the Cronos periods. Explore and attendance payouts have headless coverage. Verify client displays, equipment bonuses and account-wide dispatch separately. Fishing has a separate handler module.

Only desktop testers mark checkboxes. Source keys stay in Markdown comments. Unresolved labels are omitted from the totals. Use DARKBLOOD_STRINGS for the extracted localization_st directory. Rank names fall back to the first rank.

Updated **November 29, 2026**. Target client `DarkBlood.exe` has SHA-256 `a82ae3d7…c931` (see the README).

Final objective: launch without the original services, establish a local session, persist character and world
state, enter maps and dungeons, and provide offline single-player and LAN multiplayer gameplay.

This file lists **what is still open**. Finished work is recorded in `docs/STATUS.md` (evidence log), per-opcode
state in [`docs/OPCODE_REGISTRY.md`](docs/OPCODE_REGISTRY.md), and the per-domain field coverage in the README
progress table and [`docs/UNMAPPED_FIELDS.md`](docs/UNMAPPED_FIELDS.md).

---

## Milestones

| Milestone | Scope | Status | Remaining |
|---|---|---|---|
| **P0 Enter the World** | Handshake, auth, lobby, selection, town | Done | — |
| **P1 Transport & Serialization** | ProudNet framing, JSerBuffer, crypto | Done | Server→client encryption, `0x1D` ACK, UDP (below) |
| **P2 Lobby & Account** | Character list/create/delete, SQLite store | Done | Multiple accounts |
| **P3 Gameplay & Economy** | Combat, dungeons, drops, store, level-up | Mostly done | Monster AI/damage, live checks of the 11-20 work |
| **P4 Assets & Config** | JPK unpacker, normalized `assets/` tables | Mostly done | Skill formulas, `DarkbloodKR.ini` flags |
| **P5 Stability & Launcher** | Steam shim, `gamectl`, MCP, dashboard | Mostly done | Full network isolation, test-client staging, release build |
| **P6 Multiplayer & Relay** | Relay, town presence, party, rooms | In progress | Town movement, shared-run recovery and party validation |
| **P7 Commerce & Post** | Trade, mail, stalls, broker, depot | Done | Native two-player trade and other live checks |
| **P8 Guild & Arena** | Guild bank/skills, duels, arenas, ranks | Mostly done | Arena lobby loading after channel confirmation, Arena match flow, duel acceptance/combat, guild war and siege |
| **P9 Architecture** | Schema-generated messages, opcode registry | Mostly done | Items below |
| **P10 Rust port** | Python to Rust, launcher first | In progress | Server, tools, tests |

---

## Open work

### Protocol and transport (P1)
- [ ] Investigate the `0x1D` control message and its official ACK (current `0x1F` reply is exploratory).
- [ ] Optional server→client encryption (symmetric AES) when the client enables it.
- [ ] Evaluate a UDP route for fast position sync (`JP2PClient` type `0x27`).
- [ ] Recover the source of the `ffffff7f` request header word (runtime dependent; see PROTOCOL.md).

### Account and lobby (P2)
- [ ] Multiple accounts and profile switching.
- [ ] Continue field recovery in [the schema inventory](docs/UNMAPPED_FIELDS.md).
  The broad pass recovered town, attendance, guild, party, shop and login fields.
  It also corrected the dungeon entry and clear count key encoding and restored
  bulk sell preferences at login. Trace the remaining lobby quest and card
  collections, Arena combat records and guild and dungeon structures.

### Gameplay (P3)
- [x] Attendance message routing (calendar and rewards incomplete), native GM cheat opcodes, fishing (9/9), guild domain sweep.
- [x] Fishing cast loop from DictKairo:LoadFishing (live-verified 2026-11-27); town GTargets from the maps.
- [x] Gathering nodes and `2177` seen live (W19); profession/recipe learning requirements (`DemandLv`, `DemandProficiency`, `DemandSkill`).
- [x] Crafting (`DictKairo:LoadMaking`, 1947 recipes) through `2177`/`2496` (headless; W21 live check pending).
- [ ] Live-check implemented fishing boost items (`AddGroup`) and fishing permits (Type 47 items, `2541`/`2542`); `DictKairo:LoadRegenrevision` meaning; `2281` cheat init proficiency.
- [x] Constructor defaults in the 2007 details (24-byte options block) and non-zero `nAuthLevel` in 5020 (`gm_mode`).
- [ ] Live-check the random-box success notification (`2196`) and confirm the expected learned-skill map after subclass promotion.
- [ ] Verify authoritative monster aggro and damage. Attack, defence, critical, threat and target range inputs now load. The room host still simulates combat.
- [ ] Live checks for the 11-20/21 work: gate history and quest variants, EXP bar, town AR, chest names,
  counter achievements, revive layer, floor gold, stress, 6012 View Info, 5022 host promotion, 2134 memo.
- [ ] Zero-filled fields in the result (5018) and gate (5044) messages, remaining non-achievement group conditions (`2331`/`2332`, Type 2/3), item dyes (see `docs/UNMAPPED_FIELDS.md`).

### Assets and configuration (P4)
- [x] Parse skill damage formulas and cooldowns (`Data/Dict/skill.lua` -> `assets/skill_formulas.tsv`, `progression.skill_formulas()` / `estimate_skill_damage()`).
- [ ] Investigate `DarkbloodKR.ini` flags and client customization toggles.
- [ ] Optional: fix the shipped English UI text in `Data/localization_st/ui_st.dat` (UTF-16, `ID<TAB>text`), on a
  separate copy only, never through the `research/client/Data` junction. Known mistranslations: `UI_504` "Item"
  heads the channel list's Category column; `UI_1213` "Character" heads the server list's count column.
  Deferred by the user (2026-11-16).

### Stability and tooling (P5)
- [x] Verify complete network isolation: hook `ConnectEx` (via `WSAIoctl`), IPv6 (`AF_INET6`), UDP (`sendto`/`WSASendTo`), and DNS sinkhole (`gethostbyname`/`getaddrinfo`) in `client_hook/patches/network_redirect.c`.
- [x] Automatic test-client staging (`stage_client_folder()` in `tools/launcher/launcher.py` — copies EXE, backs up `steam_api.dll`, creates `Data` junction, deploys hook).
- [x] Release build producing a portable launcher zip (`tools/release/package.ps1` + `.github/workflows/release.yml` with prebuilt x86 `steam_api.dll`). The Rust launcher self-updates from GitHub Releases; Python-era installs (v0.7.0-alpha and earlier) update onto it once.
- [x] Block `mon.changyou.com` / `changyou.com` / `jcrsoft.co.kr` monitoring & patcher hostnames via DNS sinkhole in `network_redirect.c` (`docs/CLIENT_LEADS.md`).
- [x] Steam shim: replaced `(void*)1` placeholders on `SteamApps`, `SteamUtils`, `SteamNetworking`, and `SteamClient` with safe 48-slot stub vtables (`client_hook/steam_api_hook.c`).

### Multiplayer (P6)
- [ ] Town send throttle (limit 8/2 selects a 2000 ms per-peer branch) and remote-position drift handling
  (`peer+0x108`, path request): see `docs/CLIENT_LEADS.md` lead 1.
- [ ] Retest town movement after relay fixes for character switches and encrypted frames. Investigate remaining desync/latency (worst with world-map click-to-move): decode relayed P2P messages with the
  server-generated keys and compare against the peer view.
- [x] Answer 5060 (room member info) and 5088 (party looting mode).
- [ ] Validate the corrected 5051 invitation notice in the client dialog.
- [ ] Profile client revision eligibility and playback separately from relay forwarding; per-instance command
  ownership for shared room work.
- [ ] **Shared dungeon instances**:
  - Two headless sessions cover contested loot, host departure and town reconnect. Test shared runs, loot ownership and reconnects with two clients. Complete the 5004 member fields and verify relay routing.
  - Live-check the manual host handover (5021 -> 5022, headless-verified 2026-11-26) in the party room UI.
  - Live-check party 5014 (`player_count`, shared `rand_seed`, `peer_skills`, headless-verified 2026-11-26); the pet map's key and consumer remain open.
  - Synchronize monster health, damage numbers and boss cinematics (party death/revive `5093`/`5094` broadcast and teammate revive headless-verified 2026-11-30).
  - [x] Shared party rank, card reward selection (`5090`/`5091` broadcast to party peers), and return-to-gate (`5052`/`5053` broadcast) at dungeon finish (headless-verified 2026-11-30).

### Guild (P8)
- [x] Send guild funds, roster channel locations, persistent history and grade updates.
- [ ] Check funds, history, channel locations and rank changes in native guild windows.
- [ ] Guild war declaration and native castle combat. Officer and team packets plus GM-driven gate and flag transitions have headless coverage.
- [ ] Mount summoning (`ridecall`) and pet items (`PetCall`) live checks.

### Architecture (P9)
- [x] Move the character layout, character creation and remaining hand-built game replies into the schemas.
- [x] Enforce annotated function signatures throughout the server package with mypy.
- [x] Remove the invented party opcodes (2100-2107), which the client names as cheat messages and does
  not handle (removed 2026-11-29). (The invented 5021/5022 square notices were removed on 2026-11-26; those opcodes are the room-host pair.)
- [ ] Rust backend for `tools/codegen/gen_messages.py` that emits the same schemas as Rust types.
- [x] Refactor backlog (surveys 2026-11-26/27), done 2026-11-27: `send_to`/`find_char`, `_reply_and_sync`,
  one quest mission table, `gold` as the only AR field plus `gold_of`/`add_gold`/`spend_gold`, named result codes
  instead of literal 1, arena state on the server (`ArenaState`), explicit session state, hoisted message imports,
  `tsv_rows`/`bundled_asset` loaders, typed messages for every former `struct.pack` reply, the longest handlers split
  into steps, and feature modules (`arena/` package, `dungeon/gate.py`, `inventory/consumables.py`,
  `character_select.py`, `quest_npc.py`).
- [x] Function-local imports hoisted to module level (2026-11-27): 105 of 108 moved; the 3 left break real cycles
  and are commented (`entities/character.py`, `world.py`, `player_management/characters.py`).
- [x] Second refactor pass (2026-11-27): `handlers/quests/` package (start, objectives, complete, promotion,
  journal, wire, npc), `stores.py` loaders on `bundled_asset`, no `except Exception: pass` around notifications
  (stall notices now reach the seller's own square/layer), and the league ladder built from stored characters.
- [x] Record league results: `5180 ArenaFinishGameReq` -> `5179 ArenaFinishGameNot` persists Elo rating, win/lose/draw, win streak and league points on `char['league_arena']` and populates the `2550`/`2552` ladder (headless-verified 2026-11-30).
- [ ] Reduce the unmapped fields shown in the README progress table (the number that matters most for fidelity).

### Rust port (P10)
The project has completed its migration from Python to Rust on `feat/rust-port`, following `tera-server-emulator`. The Python server (`src/darkblood/`, `run_server.py`), Python test suite (`tests/`), Python launcher (`tools/launcher/`), and Python message codegen (`tools/codegen/gen_messages.py`) have been retired.
- [x] Launcher: `crates/launcher` (`darkblood-launcher`) on the shared [`emu-launcher`](https://github.com/RealmRevival/emu-launcher) kit, launching `darkblood-server.exe` directly and showing the packaged changelog in portable releases.
- [x] Rust workspace (`crates/{crypto,codegen,protocol,assets,database,server,tools,launcher}`): all 388 former Python handlers ported 1:1 into domain modules (`handlers/*`, shared logic in `game/`), with no fallback ACK table left, 906 generated structs across 18 domains, SQLite persistence (`rusqlite` bundled), JPK archive CLI, and pure-Rust CI (`.github/workflows/ci.yml`).
- [x] `feat/rust-port` merged into `main` (2026-12-11); work continues on `main`.
- [ ] Live client (`DarkBlood.exe`) verification against `darkblood-server.exe`.

---

## Verification

Headless suite: `cargo test --workspace --locked` (integration tests in `crates/server/tests/` drive the server with the Rust
`HeadlessClient`; real handshake and encryption, no window). CI runs it on every push (`.github/workflows/ci.yml`).

Live checks: every behaviour that is headless-verified but not yet confirmed in the client is listed in
[`docs/LIVE_CHECKS.md`](docs/LIVE_CHECKS.md) with steps and expected results (use `tools/automation/gamectl.py enter-lobby`;
launch the client only to confirm it parses a changed response).

Still to write:
- [x] Fuzz JSerBuffer varuints and scalar widths; out-of-order packets (gameplay before auth); truncated-frame floods (`tests/test_fuzz_and_load.py`).
- [x] 10 simultaneous headless clients (login, select, town presence & chat) with broadcast delivery checks (`tests/test_fuzz_and_load.py`).

---

## Future tools
- [ ] Live packet inspector tab in the launcher (`tools/launcher/launcher.py`).
- [ ] Asset modding toolkit: browse, modify and repack JPK archives; quest-string localization.
