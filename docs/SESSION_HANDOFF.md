# Session handoff — 2026-12-13

Pinned emu-reporting for playtest pagination and datasheet coverage. Summary output matched all existing register pages on isolated copies. Game data and labels remain local.

Added repository-wide CODEOWNERS coverage for maintainer review of pull requests to main.

Retired the Python launcher screenshots. The install guide now explains when the Rust launcher applies client patches and server options.

RealmRevival now hosts the project and shared libraries. Keep the old GitHub namespace unused so installed launchers can follow redirects.

Run cargo run --release --locked -p darkblood-assets --example load_bench for 11 warm samples or use the perf PR label. The median excludes destruction.

Release checks run independently before packaging. Manual builds default to artifacts and version tag pushes still publish.

CI now gates parallel Windows tests, Clippy and Linux code generation on formatting and aggregates CI result.

Set DARKBLOOD_PROFILE_PATH to a CSV path to measure dispatch and write a report on Ctrl+C.

The pinned emu-assets parser checks TSV widths and keeps source line numbers. Game schemas stay local.

Lifecycle tests use emu-testkit for loopback reservations, release checks and deadlines.

The pinned emu-runtime crate handles listener rollback and a five-second session grace period.

The launcher validates option categories, keys, sections, ranges and presets. A round-trip test reads the resulting INI with the Rust server parser. Direct startup still requires explicit GM enablement.

darkblood-codegen --check covers generated messages and docs/SERVER_ROUTES.md. The 391 declared request arms include 17 ignored, seven default replies and one marked partial. This is static coverage.

The 73 gameplay tables declare ordered columns, numeric fields and key widths in assets/src/tables.rs. The verifier rejects malformed AP values, duplicate levels and short rows while allowing repeated starter equipment owners.

Await RunningServer shutdown before reusing ports. Lifecycle tests cover failed GM binding and restart with two game clients, relay and GM sockets.

Copy `docs/releases/TEMPLATE.md` for the next tag. Give each change or limitation its own bullet. Keep migration steps numbered. See `tools/README.md`.

The catalog separates 3,749 monsters from 923 AI profiles. Guild learning checks 119 ranks. Siege teams and officers persist. GM tests cover breach and capture. The town relay now forwards decrypted movement frames and handles character changes. Verify desktop behavior separately.

Two headless sessions verify contested loot, host handover and reconnect to town. All 54 achievement groups with named prerequisites resolve transitively. The 37 title rewards derive from saved achievements. Verify title display and relay movement on desktop.

[Datasheet coverage](DATASHEETS.md) tracks every gameplay TSV and dictionary load sections, including repeated calls. Run --check after regeneration. Unmatched headers and test names are review leads. Only manual checkboxes record client passes.

Cronos and Forest of Oblivion now persist claims and inventory together. Headless regression covers replay and early claims. Check selection indices, dates, status display and multi-character dispatch in the client. See PROTOCOL.md.

The handler split keeps the same protocol entry points. Guild membership, permissions, treasury and skills, arena rooms, teams, duels and results, life skills, GM commands and pet operations now have separate modules. See the roadmap for the remaining desktop checks.

The [playtest register](manual/README.md) links each indexed name to the checklist and shows passes per name for quests, classes, skills and dungeons. The coverage report counts named and unresolved candidates separately from tester results. Summary refresh preserves the last source report.

Citadel round rewards use 770 weighted entries across five maps and seven level bands. The server interprets regular counts as cumulative, box type 0 as regular and 1 as completion. Active runs pay sequential round differences once per character. The 5346 item vector is populated, but the display map remains empty. Verify the panel, party delivery and box timing on desktop.

Citadel now checks round numbers against the ten reward rows before ranking a clear. The asset loader also validates four Explore durations and the Cronos periods. Fishing has a separate handler module.

Only desktop testers mark checkboxes. Source keys stay in Markdown comments. Unresolved labels are omitted from the totals. Use DARKBLOOD_STRINGS for the extracted localization_st directory. Rank names fall back to the first rank.

## Release v0.8.0-alpha: Python -> Rust update path (2026-12-11)

- Workspace version `0.8.0-alpha` (was `0.1.0`, so the launcher would have offered v0.7.0 as an "update").
- `tools/release/package.ps1` (run by `release.yml`) writes the portable zip (one top-level folder),
  the Inno Setup installer (`installer.iss`, per-user), `SHA256SUMS.txt` and `<zip>.sha256`; it ships the
  Rust launcher as `DarkBloodLauncher.exe`, `docs/gm_ids` and `Migrate-Python-Characters.cmd`. Release
  notes: `docs/releases/<tag>.md`. See `tools/README.md` for both updaters' expectations.
- `Database::open` sets a Python store aside as `darkblood.db.python-legacy.bak`;
  `darkblood-tools migrate-python-db` (`crates/database/src/legacy.rs`) imports it, keeping ids.
  The launcher quits after starting the installer, and restarts itself after a portable update.
- Verified locally: v0.7.0 zip installed and updated by the v0.7.0 updater (old launcher running) ->
  Rust layout, data/ini kept; server on the legacy DB + `probe`; launcher opens and clears `*.old`;
  `emu-launcher-core` portable update over local HTTP; migration of 15 characters from three real
  Python DBs with no field differences; `python_db_migration` test selects a migrated character into
  town; installer: silent install, silent update with the launcher running (closed and reopened,
  data kept), uninstall keeps `data/` and `research/`.

## Tester reports: mount dye, citadel rounds (2026-12-11)

- **Mount dye** (`2210`): dyes of kind `mount` were consumed without effect. The coloring page sends the
  riding id (ride code hash, sign-extended) as `target_uid`; the server now stores the 10-byte block
  (part, colour, effect; at most two, by part) on `RidingRecord.dye_colors` and pushes `2436` before
  `2211`. With no matching id and a single owned mount, that mount is dyed. Live check pending.
- **Citadel stuck after round 1** (`2599 CitadelRoundClearReq`): the 2026-11-29 "refuse unimplemented"
  pass made it answer `JERI_INVALID_STATE`, so the client never loaded round 2. It acknowledges again
  (`next_round = cur + 1`). Round rewards (`5346`) and the clear-time rankings are still missing.
- **Martial Artist skills**: the server treated tonfas (`WTof`) and shurikens (`Wshu`) as off-hands and
  refused them in the right hand. The item table gives them weapon types 12 and 10, the `ReqWeapon` of
  the second Fighter/Thief subclass skills (first subclass: gauntlet 11, dagger 9), so those skills could
  never fire. Only shields and books are off-hands now; new Fighters/Thieves get the second weapon in a bag.
  Found from the tester's save (class `0x55`, skills 460-477) and the decoded `dict/skill.lua`.
- **Item sockets**: Item `+0x20` is `MagicSlotNum` (sent as `0xFFFF`, so no sockets and no gem/enchant
  page). Costumes now send `ZamSlotNum` (`avatar_zam_slots.tsv`), equipment 2 slots (hypothesis, max 4);
  `2362`/`2364` insert/remove `Cmag*` gems (`zam_gems.tsv`), `2254`/`2256`/`2258` enchant with magic
  stones (`magic_stones.tsv`), remove options and expand slots. Gems are no longer wearable. Tables come
  from `tools/reverse/export_socket_tables.py` (Lua 5.1 data loader `luadata.py`). Live check pending.
- **Citadel speed ranking**: schemas for `5376`/`5377` (ranking page), `2695`/`2696` (previous season)
  and `5380` (comment; the client has no `5381` handler). The server times each run from game start
  to round 10 (`2599`) or a `5017` clear, keeps the best time per map per ISO week, and ranks by maps
  cleared then total time. The first request or clear of a new week settles the old season and mails
  the `dict/dungeonseason.lua` rewards (ranks 1-32: `IRpr1R277`/`IRor1R278`, rank 1 the `IRdp1M274`
  mount; `citadel_rank_rewards.tsv`). Row fields `+0x10`, `+0x14`, `+0x72`, cell `grade`/`round`
  are not recovered; class, level, guild and comment placement are hypotheses. Live check pending.
- **Still open**: citadel round reward boxes (`5346 CitadelRewardNot`, `DictCitadel:LoadReward` box
  counts and `LoadCitadelRewardItemGroup`); its map layout is not recovered.

## CI cache and verification (2026-12-11)

- CI caches Cargo builds (`Swatinem/rust-cache`, saved from branch pushes only), cancels superseded
  runs only on PRs so every push is verified, and uses `actions/checkout@v5` (Node 24).

## 1:1 Python -> Rust handler port completed on `feat/rust-port` (2026-12-11)

- **All 388 former Python `@packet_handler` routes are owned by real Rust handlers** in
  `crates/server/src/handlers/{lobby,dungeon,social,mail,pets,inventory,life,guild,skills,quests,commerce,arena,gm}`
  with shared game logic in `crates/server/src/game/` (progression, inventory, character, party,
  world, loot, quests, achievements, league, guilds, life_targets, gm). `dispatch.rs` now only tries
  the domain `route` functions; the legacy match, `handlers/parity/` and the old flat modules are gone.
  Unknown opcodes are logged and get no reply, like the Python dispatcher.
- Database: mail table (`crates/database/src/mail.rs`), Python-shaped `CharacterRecord`/`AccountRecord`
  fields; assets: life-skill tables, dungeon prizes, quest chain entries and objectives.
- **Tests realigned with the Python behaviour** (the handlers were checked against the Python source, and the old
  assertions were wrong): no `5050 PartyInviteAck` on a successful invite; `2077` arrives before
  `2283 PromotionNot`; random upgrade (`2284`) is refused with `JERI_INVALID_STATE` as in Python;
  pet hatching (`2464`) needs a carried `Pegg*` egg; `2444` accepts only achievement-table hashes and
  `2446` accumulates per division; account cash starts at 0; paid dungeon chests need rank >= 1.
  Random-order assumptions (roulette reward type, 0-EXP monsters, starter bag capacity) were removed.
- Verified: `codegen --check`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`,
  `cargo test --workspace --locked` (78 tests, 3 consecutive green runs), `verify-assets`.
- `AGENTS.md` now describes the Rust-only workflow (CI command set, server layout, schema -> codegen ->
  route arm -> `HeadlessClient` test). The first town load of a connection ends with a `[Server]` chat line
  naming the project and its GitHub link (the test helper `town_ready` consumes it).
- `NOTICE.md` adds AGPL section 7(b) terms: every version must keep showing users the `[Server]` author
  attribution; release ZIPs ship `LICENSE` and `NOTICE.md`. Draft PRs #191 (arena channel test) and #192
  (portable changelog) were integrated, and `feat/rust-port` was merged into `main`; work continues on `main`.
- **Next**: live client (`DarkBlood.exe`) pass against `darkblood-server.exe` (lobby, town, dungeon,
  party, GM console).

## Live client wire fixes, 227 stateful handlers & launcher v0.4.2 (2026-12-06)

- **Live ProudNet / lobby fixes**:
  - Fixed `0x26` AES packet decoding in `crates/server/src/transport.rs` and `headless.rs` (skip `mode: u8` at offset 1 and `u16` reliable encryption counter prefix before inner message).
  - Routed `2402 DbListReq` to `lobby::handle_db_list` (was returning empty default in `fallbacks.rs`), fixed `GameServer` flags (`flag_a=false, flag_c=true` to avoid Capture Character Name event popup), restored single `Channel 1` (`a=0, load=100`), added `RelayAddressNot` on `5028 JoinSquareReq`, and resent full inventory on `2082 ClearTutorialReq`.
- **100 additional stateful handlers ported from Python (227 real routes in `dispatch.rs`)**:
  - Dungeon combat (`5063 MonsterDeadReq` EXP/level-up/quest kills/floor loot, `5065 PickUpItemReq` AR & items, `5017 FinishGameReq` ranks/rewards/clear history, room management, `2353 TutorialMonsterDeadNot`).
  - Complete `2007 SelectCharacterAck` (`depots`, achievements), offline Steam Cash Shop (`2712`/`2713`), skills (`ModifySkillSpeech`, `UpdateSkillLocked`, `UseLearnSkillItem`, `DualSkillChangeIndex`), `inventory_ext.rs` (25 crafting/Avatar Zam/consumable handlers), `pets_life.rs` (25 pet/mount/card handlers), native GM opcodes (11 handlers) + expanded GM bridge, party/friends/guild admin/roulette/personal shop buy.
- **Launcher (`emu-launcher` `v0.4.5`)**:
  - The portable ZIP includes the changelog for the packaged commit range. The launcher reads it offline and uses Git history from its own checkout in development.
  - Fixed GM dropdown overlay z-order (`deferred` + `.occlude()`), white command names, inline `Params:` bar above command input, top `PINNED` bar, searchable two-column `ID — Name (Extra)` dropdown pickers loaded from `docs/gm_ids/*.md` (items, equipment, monsters, skills, quests, buffs, NPCs, mounts) with auto-open on typing and resolved name display, transparent emblem, automatic child-process shutdown on close, GitHub Releases self-updater (`Check Updates` / `Install`), and `.zip` diagnostics export.
- **Complete 387/387 Python handler & test parity (`python_parity_suite.rs`) and domain subfolder reorganization**:
  - All 387 former Python `@packet_handler` routes are explicitly routed in `dispatch.rs`; removed dead 1,754-line `fallbacks.rs` and reorganized `crates/server` (`frontend/`, `state/{rooms,economy}`, `handlers/{lobby,dungeon,inventory,commerce,social,guild,arena,pets,quests,gm,parity}`), `crates/launcher` (`client/`, `config/`, `ui/`), and `crates/database` (`models/social.rs`).
- **Character creation, lobby preview, AP, Cash Shop Premium & QuestHistory parity fixes**:
  - Replaced `CharacterRecord.appearance: [u8; 8]` (which truncated 32-bit `face`/`hair` hashes to `u8`, rendering characters headless) with `CharacterAppearance { body_sliders, face: u32, hair: u32, extra }`, fixed `2012 -> 2013 + 2009` correlation, `LobbyCharacterEntry`/`CharacterWorldDetails` defaults (`guild_uid = -1`, `u2e = 7`, `bonus_rate = 1.0`, `DEFAULT_PLAY_OPTION`, `sp_values` pair), equipment bag `bag_id = 1` + 5-slot `Ibaga0004`, and starter weapon slot assignment.
  - Fixed `total_ap(level)` to sum `2..=level` (Lv 1 starts at 0 AP, matching Python) and `2050`/`2697` skill learning to charge exact multi-step `skill_learn_cost(idx, cur, target)`.
  - Fixed Cash Shop (`2712`/`2713`/`2392`/`2394`) to store purchased `ProductID`s in `AccountRecord.cash_items` (Premium inventory, also synced in `2007 SelectCharacterAck`) and claim them into bags via `2394 BillingUseItemReq` -> `2395 BillingUseItemAck`.
  - Added `2410 QuestHistoryNot` emission after `2007 SelectCharacterAck` so the client's quest manager initializes town questlines and NPC `!` markers.

## Full Rust workspace port on `main` (2026-12-06)

- **Workspace layout (`tera-server-emulator` model, all `.rs` files carry `SPDX-License-Identifier: AGPL-3.0-only`)**:
  - `crates/crypto` (`darkblood-crypto`): FIPS-197 AES-128/192/256 ECB + CRC-32 ProudNet envelope, RSA-OAEP-SHA1 (`PKCS#1` DER), JPK 73-byte cipher.
  - `crates/codegen` (`darkblood-codegen`): parses all 18 `schemas/*.jsch` + `assets/protocol/opcodes.tsv` and emits `crates/protocol/src/messages/*.rs` (906 structs / 835 messages) with `--check` drift verification.
  - `crates/protocol` (`darkblood-protocol`): `jhash`, ProudNet framing/scalars, `JSerReader`/`JSerWriter`/`JEvent` (with zlib), `OpcodeTable`, `ResultCodeTable`, `types::{Item, Bag, ActiveQuest}`, and all 18 generated message domains.
  - `crates/assets` (`darkblood-assets`): loads all 61 `assets/game/**/*.tsv` tables, protocol TSVs, and `darkblood_options.ini`.
  - `crates/database` (`darkblood-database`): `rusqlite` (`bundled`) SQLite persistence with WAL mode and atomic multi-character saves.
  - `crates/server` (`darkblood-server`): Tokio async game server (`:9400`), ProudNet P2P relay (`:9401`), GM TCP bridge (`:9402`), typed opcode dispatcher, domain handlers (lobby, square/town presence, inventory, skills, quests, dungeon rooms/rewards/revive, social/mail/party/chat, arena/duels/league Elo, commerce/fishing, GM), plus Rust `HeadlessClient` integration test suite.
  - `crates/tools` (`darkblood-tools`): CLI for `jhash`, `verify-assets`, `jpk-decrypt`/`jpk-encrypt`, and live `probe`.
  - `crates/launcher`: now prefers `darkblood-server.exe` when built and falls back to `run_server.py`.
- **Full Rust port & Python retirement (2026-12-06)**:
  - All 388 former Python server opcodes are now owned in `crates/server` (stateful handlers in `handlers/{lobby,square,inventory,skills,quests,dungeon,social,guild,arena,commerce,pets_life,gm,extended}.rs` + 261 typed schema ACK routes in `handlers/fallbacks.rs`).
  - Added full JPK archive reader/extractor (`jpk-list`, `jpk-extract`) to `crates/tools`.
  - Retired and removed `src/darkblood/`, `run_server.py`, `tests/`, `tools/launcher/`, `tools/codegen/gen_messages.py`, `pyproject.toml`, and `requirements-dev.txt`.
  - `.github/workflows/ci.yml` is now 100% Rust (`codegen --check`, `cargo fmt`, `cargo test --workspace --locked`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `darkblood-tools verify-assets`).
- **Next**: live client (`DarkBlood.exe`) check against `darkblood-server.exe`, then merge `feat/rust-port` into `main`.

## Rust launcher, shared emu-launcher kit and local-only addresses (2026-12-04)

- **Direction:** the project moves from Python to Rust, like `tera-server-emulator`; the C#/.NET plan is retired (ROADMAP P10, AGENTS.md).
- **Rust launcher:** `crates/launcher` (`cargo run --release -p darkblood-launcher`) is built on the shared [`emu-launcher`](https://github.com/RealmRevival/emu-launcher) kit, now taken from crates.io (`emu-launcher-core`/`emu-launcher-ui` `0.3`, which adds self-update from GitHub Releases; the launcher does not use it yet). It has News & Server (Git changelog with commit badges and pager, editable host/game/relay ports, account, 1-4 clients, game and relay latency, start/stop `run_server.py` with output in `logs/launcher_server.log`), Patches & Hacks (all toggles and multipliers) and GM Commands (shown when `gm_mode` is on; catalog parsed from `docs/GM_COMMANDS.md`, examples, `;` macros, pins in `data/gm_pins.json`, target character from the GM bridge, delivery through the hook's GM channel with the bridge as fallback). Play deploys the hook, releases the single-instance mutexes and tiles 2-4 clients. The header badge stages a client folder after the SHA-256 check; Build & Deploy Hook runs `client_hook/build.bat`. Five Rust tests pass; the desktop run is pending.
- **Shared option schema:** `assets/launcher/options.json` is the single source for toggles, multipliers and categories; `darkblood.core.options` builds `OPTIONS`, `NUMERIC_OPTIONS`, `PATCH_META` and `CATEGORIES` from it.
- **Addresses removed from tracked files:** the hook uses names from `client_hook/addresses.h`, with values in the gitignored `client_hook/addresses.local.h`; the extraction tools read `research/client_addresses.local.json` through `tools/client_addresses.py`. Comments, docstrings, schemas and docs no longer carry VAs, Ghidra labels or decompiled code; generated messages and progress were regenerated. The rebuilt hook matched the previous build instruction for instruction except for one log call. The annotated originals are in the local `research/address_archive/`, and machine paths moved to `docs/LOCAL_NOTES.md`. Earlier commits still contain the addresses; rewriting history would need a force push, which AGENTS.md forbids.
- **Release:** the release workflow writes the address header from the `DARKBLOOD_HOOK_ADDRESSES` secret, which still has to be set (`docs/CLIENT_HOOK.md`). CI gained a Rust launcher job.
- Python: 371 tests, generated messages and progress checks pass.
- **Next:** desktop check of the Rust launcher (inputs, Patches save, GM send through the channel, multibox launch), then the self-updater and release packaging in Rust before retiring `tools/launcher`.

## Older sessions

Sessions from 2026-11-30 and earlier are in the gitignored `docs/SESSION_HISTORY.local.md` on the owner's machine; git history keeps them as well.

## Verification status

- **Rust workspace**: `cargo test --workspace --locked`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo fmt --all -- --check`, `codegen --check` and `verify-assets` pass (78 tests).

## Open targets / next investigations

- **Handlers that refuse, as in Python** (`JERI_INVALID_STATE`): random upgrade, spirit change, Avatar Zam insert/erase/merge and avatar merge still need recovered client rules.
- **Launcher**: searchable ID pickers for GM item/skill/monster parameters in `emu-launcher-ui`.
- **Roadmap priorities (`ROADMAP.md`)**: Shared co-op dungeon instances, town movement desync, remaining unmapped fields (`docs/UNMAPPED_FIELDS.md`).
