# Tools

The server, launcher and tools are Rust crates (`crates/`). This folder keeps the
scripts that are not part of the workspace.

| Folder | Contents |
| --- | --- |
| `release/` | `package.ps1`: builds the portable zip and, with `-Installer`, the Inno Setup installer (`installer.iss`) from `target/release` and `client_hook/steam_api.dll`. The release workflow runs it; it works in Windows PowerShell 5.1 and PowerShell 7. `Migrate-Python-Characters.cmd` ships in both packages. |
| `reverse/` | Dark Blood–specific binary/data exporters: `export_citadel_rewards.py`, `export_socket_tables.py` (use `emu_research.luadata` from [emu-research](https://github.com/RealmRevival/emu-research)), `debug_client.c` (`build_debugger.bat`). Shared Ghidra scripts and `decomp.ps1` live in `RealmRevival/emu-research`. |

## Release packaging

Manual Release runs require a version tag and upload artifacts only by default.
Select publish explicitly to create a release. Pushing a version tag still publishes.
Keep one portable zip for the Python updater.

Build the binaries (`cargo build --release --workspace --locked`) and the hook DLL, then run
`powershell -File tools/release/package.ps1 -Tag v<version> -OutDir dist` from the repository root.
The tag must match the workspace version in `Cargo.toml`. The script writes:

- `DarkBlood-Emulator-<version>-windows-x64-portable.zip`: every file under one
  `DarkBlood-Emulator-v<version>/` folder. The launcher is shipped as `DarkBloodLauncher.exe`.
- with `-Installer` (Inno Setup 6, `-Iscc <path>` if not in Program Files (x86)):
  `DarkBlood-Emulator-<version>-windows-x64-setup.exe`, a per-user install with `unins000.exe`.
- `SHA256SUMS.txt` with both digests and `<zip>.sha256` with the zip's.

Before tagging, copy `docs/releases/TEMPLATE.md` to `docs/releases/<tag>.md`, including
the leading `v`. Replace the TODOs and remove unused sections. Commit the summary
with the version change. After packaging with `-Installer`, preview the release with
`powershell -File tools/release/release-notes.ps1 -Tag v<version>`.
The workflow publishes `dist/notes.md` with setup instructions, the summary, grouped
commits, SHA-256 digests and a history link. A full checkout with tags is required.
For an older release, pass its tag as both `-Tag` and `-Head` and point `-PackageDir`
at a directory containing its original package digests in `SHA256SUMS.txt`.

Two updaters read this package:

- **Rust launcher** (`emu-launcher-core`): an install with `unins000.exe` downloads the setup
  program and runs it silently (it closes and reopens the launcher); a portable copy unpacks the
  zip over its folder, renaming replaced files to `*.old` (removed on the next start), and
  restarts. Both are checked against `SHA256SUMS.txt`. `data/`, `research/` and `logs/` are never
  written.
- **Python launcher, v0.7.0-alpha and earlier**: no `manifest.json`, so it falls back to the
  GitHub API, takes the release's only zip and its `.sha256`, strips the top-level folder and
  restarts `DarkBloodLauncher.exe`, which is now the Rust launcher. Keep a single `.zip` per
  release and the top-level folder, or those installs break.

The Rust server sets a Python-era `data/darkblood.db` aside as
`darkblood.db.python-legacy.bak` and starts a fresh database.
`darkblood-tools migrate-python-db [--from <py.db>] [--to <db>]` (or the `.cmd` wrapper) imports
that backup into an empty Rust database, keeping character, guild and mail ids, and lists what it
could not carry over.
