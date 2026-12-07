[🇫🇷 Français](README.md) · 🇺🇸 **English (US)**

# Sentier

**Native SSH and SFTP client for Windows 10/11 (x64), written in Rust.**

Sentier brings together, in a single window, an SSH terminal and a two-pane SFTP file
manager. It works with your existing OpenSSH files (`ssh_config`, `known_hosts`, keys)
instead of a proprietary format. It is built with strict priorities, in this order:
**1. robustness and security, 2. minimal memory and CPU use, 3. features, 4. executable
size**.

> **Current version: 7.0.1** · Windows 10/11 x64 only · GPL-3.0-only license

## ⚠️ Transparency: a fully "vibe-coded" project

**The author of this repository has no programming knowledge whatsoever.**
All of the code (Rust, Slint user interface, tests, build scripts, documentation) was
written by **Claude Code** (Anthropic), using **Opus 5.5 at high effort**. The author
designed the project, wrote the specifications (`PROMPT-V*.md`), tested the result by
hand and approved or rejected each step; they neither wrote nor reviewed the code line
by line.

What this means, honestly:
- **No human or independent security audit** has been carried out. The "audits"
  mentioned in `REPRISE.md` were performed by the AI itself on its own code.
- Automated tests (about 350 test functions), `clippy` in strict mode and `cargo deny`
  reduce the risk, but **do not eliminate it**.
- The software is provided **without any warranty** (see the license). Do not trust it
  with critical servers or data without evaluating it yourself.
- The executable is **not signed**: SmartScreen will show a warning.
- The project is developed and tested on Windows; the author cannot fix a code defect
  on their own. Reviews, feedback and bug reports are welcome.

To keep this approach manageable, everything is documented: `CLAUDE.md` (rules imposed
on the AI), `REPRISE.md` (full status, decisions, measurements, a log of every change)
and `PROMPT-V2.md` to `PROMPT-V6.md` (successive specifications; those for versions
5.2.1, 6.1 and 7 are not published, their content is summarized in `REPRISE.md`).
These project documents are written in French.

## Features

**Sessions**
- Sessions read and edited directly in `ssh_config` (`Include`, wildcards and comments
  preserved).
- Groups, tags, favorites and host status badges.
- ProxyJump (up to 4 hops, each hop verified like the target).

**Terminal**
- Full emulation (`alacritty_terminal` engine), with mouse support, selection and
  scrollback.
- Safe copy and paste: booby-trapped sequences neutralized, multi-line pastes
  confirmed.
- 17 color schemes, system fonts, transparent or blurred background, mouse-wheel zoom.
- Tabs, side-by-side groups, full screen (F11) and distraction-free mode
  (Ctrl+Shift+F11).

**Files (SFTP)**
- Two-pane "Commander" view: copy, move, rename, delete, properties and permissions.
- Transfer queue with conflict handling.
- Drag and drop from File Explorer (after confirmation).
- Downloads marked by Windows as "from the Internet".

**Tunnels**
- Local port forwarding and authenticated SOCKS proxy, listening on `127.0.0.1` only,
  started manually, 64 simultaneous connections at most.

**Keys and hosts**
- Ed25519 key generation and public key installation on a server.
- Known hosts management (`known_hosts`).
- Windows OpenSSH agent supported for authentication.

**Convenience**
- Command palette (Ctrl+Shift+P) to find a session or a command.
- Configurable shortcuts (default Ctrl+F1…F9: go to session N), never global and never
  sent to the remote server.
- Custom actions (local commands, no shell, confirmed by default), local log, manual
  and automatic lock.
- User interface in **French** and **English (US)**, configurable date and number
  formats.
- Settings in 5 tabs, including a **Security** tab that shows a score from 0 to 100.

## Security

- **Strict host key checking**: never accepted silently. Only Ed25519 and ECDSA are
  accepted; RSA keys are rejected, to avoid a known, unpatched flaw in Rust's RSA
  library (RUSTSEC-2023-0071).
- **Passphrases protected** by DPAPI (encryption tied to your Windows account) and
  wiped from memory after use.
- **Lock** with Windows Hello or your Windows password.
- **Encrypted backup** of sessions (Argon2id + ChaCha20-Poly1305).
- **Untrusted input bounded and validated** (`limits` module). Network paths (UNC)
  coming from a file or an import are rejected.
- **Minimal log**: only the type, alias and result are recorded, never a secret.
- **Hardened executable**: Control Flow Guard and CET compatibility (shadow stack).
- **`unsafe` code confined** to a single crate (`platform`); the `core` crate forbids
  it (`#![forbid(unsafe_code)]`), as well as `unwrap`, `expect`, `panic!` and direct
  indexing.
- **Rejected by design**: PuTTY, Pageant, `.ppk`, `ProxyCommand`, agent forwarding.
- **No personal data** in the code, commits or history (check recorded in
  `REPRISE.md`).

## Resource usage (measurements)

Measured with one open, idle session and a local test server (details and method in
`MESURES.md`):
- **CPU: 0 ms** in total over 30 s, no animations and no repeating timers.
- **Private memory: about 19 MiB**, not counting the server.
- Software rendering (no GPU required), single executable, no installation.

These figures come from the development machine; they may vary with your
configuration.

## Architecture

A Cargo workspace of three crates (≈ 52,000 lines of Rust, ≈ 5,000 lines of Slint user
interface):

| Crate | Role |
|---|---|
| `core` | Pure, testable logic: SSH/SFTP (`russh`), `ssh_config`, `known_hosts`, tunnels, backup, limits, security score. No `unsafe`. |
| `platform` | Everything that touches Windows: DPAPI, Windows Hello, DWM (transparency), clipboard, icon. The only place where `unsafe` is allowed. |
| `app` | User interface (Slint, software rendering), controllers, terminal, translations. Builds `sentier.exe`. |

Main libraries: `tokio`, `russh`, `russh-sftp`, `alacritty_terminal`, `fontdue`,
`slint`, `zeroize`, `argon2`, `chacha20poly1305`. Every dependency is justified
(version, license, reason) in `REPRISE.md`, section 7.

## Installation

1. Download `sentier-<version>-windows-x64.zip` from the
   [Releases](../../releases).
2. Extract it wherever you like.
3. Run `sentier.exe`. No installation is needed.

If Windows SmartScreen shows a warning on first launch (unsigned executable), choose
"More info", then "Run anyway".

**Where is the data?**
- Sentier uses your OpenSSH files in `%USERPROFILE%\.ssh\`.
- Its own settings are in `%APPDATA%\SshClient\`. The internal name `SshClient` is
  kept on purpose so that existing data is not broken.

## Known limitations

- Windows 10/11 x64 only (no Linux, macOS or ARM).
- No RSA keys, no `ProxyCommand`, no agent forwarding, no PuTTY format.
- Menu bar drawn by the application: no Alt+letter accelerators and no F10.
- Continuous integration (GitHub Actions, `windows-latest`): `cargo fmt`, `clippy` and
  `cargo test` on every push to `main` and every pull request; hand tests (user
  interface, Windows Hello, measurements) remain manual.
- Full details: `REPRISE.md`, section 8.

## Building from source

Prerequisites: stable Rust with the MSVC toolchain (`rustup`) and the Visual Studio C++
build tools.

```powershell
cargo build --release --locked
# or, for an executable with no embedded local path (release build):
powershell -NoProfile -ExecutionPolicy Bypass -File tools\build-release.ps1
```

Checks: `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`,
`cargo test --locked`.

The `dev-fake-auth` feature (fake authenticator for tests) must **never** be enabled
in a released executable.

## Contributing

Feedback is welcome (issues, pull requests). Reminder: the author does not program;
every change goes through Claude Code, which must read `CLAUDE.md` and `REPRISE.md`
before acting and update the latter in the same change. The rules, including how to
report a vulnerability, are in [CONTRIBUTING.md](CONTRIBUTING.md); security
vulnerabilities must be reported privately, see [SECURITY.md](SECURITY.md). These two
files are written in French.

## License

Sentier is free software distributed under the **GNU GPL version 3 only** (file
[LICENSE](LICENSE)). It is provided **without any warranty**.

Third-party components remain under their own licenses:
- [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) for libraries;
- [NOTICE](NOTICE) for the color schemes taken from Windows Terminal.

Copyright (C) 2026 Sentier contributors.
