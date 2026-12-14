# Working instructions

## Start here

Read `docs/SESSION_HANDOFF.md` first for the latest local setup, user preferences,
verified findings and next investigation target. Update that handoff, roadmap/status and
relevant evidence notes in the same commit as the feature, fix or refactor they describe,
then push (directly on `main` for owner `saitatter`, or via PR for other contributors).

- **Never make a docs-only commit.** Documentation, handoff and status updates are always
  included in the commit of the change they document.
- **Committed handoff and session docs never exceed 200 lines.** Condense, or move older
  sessions to a gitignored `*.local.md` file; git history keeps the rest.


Read `README.md`, `docs/STATUS.md`, `docs/PROTOCOL.md`, and `ROADMAP.md` before resuming implementation.

Write and maintain all project documentation in English, as explicitly requested by the user.

## Public repository layout

`main` is the clean source-only publication branch. The earlier history remains on local `master` and includes extracted game assets. Do not push `master`, use `git push --all`, or mirror the repository. Extracted assets remain on disk but are ignored on `main`.

Goal: make the supplied Dark Blood client playable with a local offline server. Town play, dungeons, quests, inventory, economy and two-client town presence work; shared dungeon instances and many zero-filled fields remain. The current milestone and next targets are in `docs/SESSION_HANDOFF.md`.

## Environment and configuration

Machine-specific paths (workspace, supplied client, Ghidra, JDK, MSVC, REA) live in the gitignored `docs/LOCAL_NOTES.md`. The working client is `research/client/`, whose `Data` is a junction to the original game's resources.

Use the `reverse-engineer-anything` skill for shipped binary analysis. Do not spawn agents unless the user or an applicable skill explicitly asks for delegation.

## Runtime ownership

Read the workspace edition and minimum toolchain from Cargo.toml. The optional emulator-workspace skill helps compare projects. Keep build and test commands usable without the skill.

Bind all endpoints before launching tasks. Keep connections under the server supervisor and await shutdown in tests. Use isolated loopback ports and disposable databases. Test occupied ports, disconnect and restart after changing lifecycle code.

## Rust workspace

The server, tools and launcher are Rust, like `tera-server-emulator`; the Python server was ported handler by handler and retired (ROADMAP P10). The Python reference lives only in git history (`origin/main` before the port merge).

- Crates: `crates/{crypto,codegen,protocol,assets,database,server,tools,launcher}`.
- The launcher (`crates/launcher`) is built on the shared [`emu-launcher`](https://github.com/RealmRevival/emu-launcher) kit (`emu-launcher-core` and `emu-launcher-ui` from crates.io; bump the version after a kit release, and use a local `[patch.crates-io]` override to work on both). The option schema `assets/launcher/options.json` is shared by the launcher and the server.
- Python remains only in the reverse-engineering helpers under `tools/reverse/`.
- Verify every change with the CI set: `cargo run -p darkblood-codegen --locked -- --check`, `cargo fmt --all -- --check`, `cargo test --workspace --locked`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo run -p darkblood-tools --locked -- verify-assets`.

## Proprietary details stay local

Tracked files must not contain client memory addresses (VAs, Ghidra labels such as `FUN_...`), decompiled code or local machine paths. Describe the behavior instead. The hook reads addresses from the gitignored `client_hook/addresses.local.h`, the reverse-engineering tools from `research/client_addresses.local.json`, and annotated notes belong in `docs/LOCAL_NOTES.md` (see `docs/CLIENT_HOOK.md`). The annotated sources from before the cleanup are archived locally in `research/address_archive/`.

## Evidence discipline

- Check the client SHA-256 in `docs/STATUS.md` before using build-specific addresses from the local files.
- Addresses are x86 VAs, image base `0x00400000`. Memory-image offset = VA minus base; original PE file offsets have different mappings.
- The on-disk EXE is packed. Game code was recovered through a normal launch and mapped-image dump. Debugging from process creation triggered a protection error; normal launch worked.
- `research/unpacked.analysis.exe` is a derived static-analysis fixture with modified PE headers, removed loader directories, and an artificial entry seed. Never launch it as a playable client.
- `FocusedDecompile.java` uses no full auto-analysis, limited callee discovery, and inferred stack-purge metadata. Signatures, stack variables, and function boundaries can be wrong. Confirm key claims with assembly and runtime observations.
- Distinguish observed behavior, static reconstruction, and hypotheses. A decoded greeting is not login or gameplay.

## Implementation route

- Server: `cargo run --release -p darkblood-server` from the repo root, binding `127.0.0.1:9400` (game), `9401` (relay) and `9402` (GM bridge); `--port`, `--relay-port` and `--gm-port` override them. The launcher starts `darkblood-server.exe` itself. Do not restart a server the user is running; ask them to.
- Server layout (`crates/server/src`): `frontend/` (ProudNet transport, relay, GM bridge), `dispatch.rs` (tries each domain `route`), `handlers/<domain>/` (packet handlers), `game/` (shared game rules), `state/` (online players, rooms, runs). Read `docs/ARCHITECTURE.md` before adding handlers.
- Regenerate docs/SERVER_ROUTES.md with darkblood-codegen. Outer match arms in boolean opcode handlers can carry // coverage: empty or // coverage: partial on the arrow line. Check the report after formatting. Declared routes do not establish client behavior.
- New opcode = message schema in `schemas/<domain>.jsch` -> `cargo run -p darkblood-codegen` (regenerates `crates/protocol/src/messages/`) -> an `XReq::OPCODE => ...` arm in the domain's `route` -> an integration test in `crates/server/tests/` using `HeadlessClient`. **Never** match a hardcoded integer opcode in a route; always define a schema message and use its `OPCODE`.
- Probe a running server with `cargo run -p darkblood-tools -- probe`.
- Decompile with `tools/reverse/decomp.ps1 OUT.c 0xADDR...`; dump behaviour with the shim's `bp.txt` tracer and `sample.txt` sampler (see STATUS.md).
- Opcode names: `assets/protocol/opcodes.tsv`. Handler addresses: `research/client/handler_map.txt` (written by the shim on connect).
- No legacy or data-migration code until the first release: the speculative prototype and the JSON character store were removed on 2026-11-16. Change the stored format freely and reset `data/` instead of migrating.
- ProudNet scalars and JSerBuffer varints are different: width-prefixed signed integers versus seven-bit groups terminating when bit 7 is **set**.
- Game events travel in ProudNet user messages (observed type `2`). Type `1` is RMI traffic; captured `0xFA01` does not establish a game login request.
- Recover parser schemas before adding responses. Do not invent opcode tables; use the client's own table. Fields without a recovered meaning are sent as zero/defaults and marked as such in code.
- Welcome defaults are accepted by the serializer; most field meanings remain unknown.
- Character field `+0x09` is an index: value 12 crashed the client.

## Experiments and client modifications

- Use `research/client/` for new DLLs/settings. Preserve the supplied EXE and `steam_api.dll.bak`.
- Preserve all uncommitted changes. User/Gemini hook changes existed at session start; exact source backup: `research/steam_api_hook.before.c`, ignored by Git.
- Never recursively delete/move through the `Data` junction. Verify resolved paths and junction targets first.
- Do not reinstall the old ExitProcess/NtTerminateProcess hooks. Their dead definitions remain in the WIP source but are not called. `Sleep(INFINITE)` hides failures.
- Install the network hook after unpacking, in `SteamAPI_Init`. Only relocate the verified prologue `8B FF 55 8B EC`; an arbitrary five-byte copy is unsafe.
- Preserve destination ports and copy sockaddr inputs before redirecting. Do not send experiments to the original remote service.
- Current redirect covers IPv4 `connect` only. WSAConnect, ConnectEx, IPv6, and UDP are not covered; this is not complete offline isolation.
- Diagnostic vtable/callsite hooks check expected targets before patching and should only trace behavior.
- Bound test duration and stop only owned processes. The new bootstrap was stopped for the pause. Never reuse a recorded PID without verification.

## Mandatory Agent Collaboration & Synchronization Rule

Until the server emulator implementation is complete:
- **10-Minute Git Sync Cycle**: During active work, check for remote changes every **10 minutes** with `git fetch origin` and integrate upstream changes cleanly. For repository owner `saitatter`, commit and push verified changes **directly to `main`** without creating a separate PR. Other contributors push to feature branches and open/update a PR targeting `main`.
- **Semantic Commit Name Convention**: All git commits MUST strictly use the Semantic Commit / Conventional Commits format (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`, etc.) with an optional scope and a clear imperative description (e.g. `fix(lobby): swap character level and class byte order in lobby entry`, `feat(wire): add opcode 2082 clear tutorial handler`, `docs(agents): mandate semantic commit convention`).
- **Contributors & Branch Protection**: Recognized project contributors include repository owner `saitatter`, `CristianVita` (`cri999sti@gmail.com`), and `mauvalefotos@gmail.com`. Force pushes (`git push --force`) are strictly prohibited on `main`. Owner `saitatter` works and pushes directly on `main` (no separate PRs required); other contributors must contribute via feature branches and Pull Requests (PRs).
- **Never Overwrite or Lose Progress**: Always rebase cleanly, verify with `cargo test --workspace --locked`, and never perform destructive resets. Keep documentation in English and keep all evidence updated.

## Known gaps

- SteamUser implements only three initial slots; SteamFriends only the first slot. Other interfaces still return invalid placeholder `1`, and many export signatures/callbacks are incomplete.
- Server → client messages are unencrypted; fast encryption (0x27) and UDP are not implemented. Control reply `0x1D -> 0x1F` is exploratory.
- Headless tests: `cargo test --workspace --locked` drives the server with the Rust `HeadlessClient` (`crates/server/src/headless.rs`: real handshake, encrypted events, no game window). Run them first; launch the client only to verify that it parses a changed response. The user asked to avoid opening the graphics window for every test.
- `docs/CRYPTO_KEYS.md` is provisional. Existing extracted XML is malformed; do not treat it as plaintext or mass-extract using an unverified key.
- Keep game binaries, dumps, generated DLLs, captures, and unrelated user files out of Git. Keep reproducible source and concise evidence notes.

Update status/protocol/roadmap when milestones are actually verified. Gameplay requires observed character/map control and persistent state, not a splash screen.

## Shared Rust libraries

Follow the org-wide conventions in [`RealmRevival/.github/STANDARDS.md`](https://github.com/RealmRevival/.github/blob/main/STANDARDS.md)
(relational `crates/database/schema.sql`, reusable CI, shared release-notes renderer, and shared crates).
Shared server crates live in [`RealmRevival/emu-kit`](https://github.com/RealmRevival/emu-kit):
`emu-runtime` (listener lifecycle and managed shutdown), `emu-testkit` (loopback test utilities),
`emu-assets` (TSV parsing), `emu-telemetry` (optional profiling), `emu-reporting` (playtest and
coverage reports), and `emu-gm-bridge` (HTTP JSON GM bridge wire contract).
Change generic code upstream in `emu-kit` first, pin the reviewed Git revision in Cargo.toml
and commit Cargo.lock. Keep game protocols, schemas and gameplay here.

## Verification and release

Run cargo fmt --all -- --check, cargo build --workspace --locked,
cargo test --workspace --locked and cargo clippy --workspace --all-targets --locked -- -D warnings.
Also run cargo run --locked -p darkblood-codegen -- --check and cargo run --locked -p darkblood-tools -- verify-assets.
The CI result job aggregates checks. A version tag publishes a release.
Keep the updater package names and SHA256SUMS.txt stable.
