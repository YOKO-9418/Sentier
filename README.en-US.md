[🇫🇷 Français](README.md) · 🇺🇸 **English (US)**

<p align="center">
  <img src="assets/logos/sentier.svg" alt="Sentier logo" width="96" height="96">
</p>

<h1 align="center">Sentier</h1>

<p align="center"><b>Native SSH and SFTP client for Windows</b></p>

<p align="center">Terminal and files side by side, on your OpenSSH files, nothing to install.</p>

<p align="center">
  <a href="https://github.com/YOKO-9418/Sentier/releases/latest"><img src="assets/readme/download-x64.svg" alt="Download for Windows x64" height="28"></a>
  <a href="https://github.com/YOKO-9418/Sentier/releases/latest"><img src="assets/readme/download-arm64.svg" alt="Download for Windows ARM64 (experimental)" height="28"></a>
</p>

<p align="center">
  <a href="LICENSE"><img src="assets/readme/license.svg" alt="License: GPL-3.0-only" height="20"></a>
</p>

<p align="center">
  <a href="#installation">Installation</a> ·
  <a href="#features">Features</a> ·
  <a href="#security">Security</a> ·
  <a href="#verifying-a-download">Verifying a download</a> ·
  <a href="#windows-arm64-experimental">ARM64</a> ·
  <a href="#building-from-source">Building</a> ·
  <a href="#contributing">Contributing</a>
</p>

<p align="center">
  <img src="assets/readme/sentier-en.png" alt="Sentier with the Blue theme: an SSH terminal on the left, the two-pane SFTP Files view on the right" width="900">
</p>

<p align="center"><sub>On the left, the terminal (CLI); on the right, the SFTP Files view (GUI); side-by-side groups, Blue theme.</sub></p>

**Native SSH and SFTP client for Windows 10/11 (x64; ARM64 experimental), written in Rust.**

Sentier brings together, in a single window, an SSH terminal and a two-pane SFTP file
manager. It works with your existing OpenSSH files (`ssh_config`, `known_hosts`, keys)
instead of a proprietary format. It is built with strict priorities, in this order:
**1. robustness and security, 2. minimal memory and CPU use, 3. features, 4. executable
size**.

> **Current version: 7.1.5** · Windows 10/11 x64 (ARM64 experimental) · GPL-3.0-only license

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
- Automated tests (about 470), `clippy` in strict mode and `cargo deny`
  reduce the risk, but **do not eliminate it**.
- The software is provided **without any warranty** (see the license). Do not trust it
  with critical servers or data without evaluating it yourself.
- The executable is **not signed**: SmartScreen will show a warning, and Smart App
  Control (Windows 11), when on, may block it (see [Installation](#installation)).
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
- **Post-quantum** indicator in the status bar: “Post-quantum” when every key exchange
  of the session (hops and rekeys included) used `mlkem768x25519-sha256`, “Classic”
  otherwise.

**Terminal**
- Full emulation (`alacritty_terminal` engine), with mouse support, selection and
  scrollback.
- Safe copy and paste: booby-trapped sequences neutralized, multi-line pastes
  confirmed.
- 17 color schemes, system fonts, transparent or blurred background, mouse-wheel zoom;
  background of your choice: the scheme's, Sentier's or the logo's (night blue, text
  lightened if it would be unreadable).
- Tabs, side-by-side groups, full screen (F11) and distraction-free mode
  (Ctrl+Shift+F11).
- 24-bit colors announced to the server (`COLORTERM=truecolor`): vim, htop, bat… use
  all of them.
- Interface theme: System (follows Windows), Light, Dark or Blue; six key colors
  editable per theme (unreadable text is refused).

**Files (SFTP)**
- Two-pane "Commander" view: copy, move, rename, delete, properties and permissions.
- View that fits its width (narrow window, side by side): icon buttons, options in the
  "View" menu, one pane at a time, no command out of reach.
- Transfer queue with conflict handling.
- Drag and drop from File Explorer (after confirmation).
- Downloads marked by Windows as "from the Internet".

**Tunnels**
- Local port forwarding and authenticated SOCKS proxy, listening on `127.0.0.1` only,
  started manually, 64 simultaneous connections at most.

**Keys and hosts**
- Ed25519 key generation and public key installation on a server.
- Known hosts management (`known_hosts`).
- Windows OpenSSH agent supported for authentication; it is used only if its pipe
  belongs to the current Windows account, the system or the administrators.

**Convenience**
- Command palette (Ctrl+Shift+P) to find a session or a command.
- Every shortcut can be changed (Settings > Keyboard > Shortcuts), never global. In a
  console: Ctrl+A selects the typed command, then everything on a second press (setting);
  Ctrl+C copies the selection, Ctrl+X cuts the typed command or the text just pasted (with
  nothing to copy or cut, they go to the server); Ctrl+V pastes; start of line: Home or
  Ctrl+Shift+A.
- Follows the keyboard chosen in Windows (QWERTY, QWERTZ, AZERTY, BÉPO, Greek, Cyrillic…),
  Ctrl included: on a Russian keyboard, Ctrl and the C key interrupt a program.
- Custom actions (local commands, no shell, confirmed by default), local log, manual
  and automatic lock.
- User interface in **French** and **English (US)**, configurable date and number
  formats.
- Settings with navigation on the left (Interface, Console, Security), including a
  **security** review scored from 0 to 100.
- Short opening and closing animations for menus, panels and windows (can be turned
  off); never on a security dialog nor when locking.
- Space on a session: preview of its details; menu bar browsed by hovering.
- Choice of logo (original, symbol without background, black or white monochrome),
  shown on the lock screen, in "About" and as the window icon. The logo is drawn by
  the application (no image file is loaded); the executable's icon in File Explorer
  stays the original logo. Vector sources: `assets/logos/`.

## Security

- **Strict host key checking**: never accepted silently. Only Ed25519 and ECDSA are
  accepted; RSA keys are rejected, to avoid a known, unpatched flaw in Rust's RSA
  library (RUSTSEC-2023-0071).
- **Passphrases protected** by DPAPI (encryption tied to your Windows account) and
  wiped from memory after use. Limit: a program running under your Windows account
  can decrypt them; details (in French) in [SECURITY.md](SECURITY.md).
- **Lock** with Windows Hello or your Windows password. Before each connection that
  uses a saved passphrase, the verification is asked again by default; a grace period (5 to
  60 min, reset on lock) or turning this off is set in Settings > Security, as is
  which verification comes first (Hello or your Windows password). Windows
  account **without a password** (confirmed by Windows): an “Unlock” button opens
  Sentier without typing anything; the lock then stops no one in front of the PC (see
  [SECURITY.md](SECURITY.md), in French) and Settings > Security advises adding a
  password. An account that has a password never opens without it.
- **Encrypted backup** of sessions (Argon2id + ChaCha20-Poly1305).
- **Untrusted input bounded and validated** (`limits` module). Network paths (UNC)
  coming from a file or an import are rejected.
- **Minimal log**: only the type, alias and result are recorded, never a secret.
- **Hardened executable**: Control Flow Guard and CET compatibility (shadow stack;
  x64 only, see [Windows ARM64](#windows-arm64-experimental)).
- **`unsafe` code confined** to a single crate (`platform`); the `core` and `engine` crates forbid
  it (`#![forbid(unsafe_code)]`), as well as `unwrap`, `expect`, `panic!` and direct
  indexing.
- **Rejected by design**: PuTTY, Pageant, `.ppk`, `ProxyCommand`, agent forwarding.
- **No personal data** in the code, commits or history (check recorded in
  `REPRISE.md`).

## Resource usage (measurements)

Measured with one open, idle session and a local test server (details and method in
`MESURES.md`):
- **CPU: 0 ms** in total over 30 s; no repeating timers, nothing moves at rest (the
  opening and closing animations only use one-shot timers).
- **Private memory: about 19 MiB**, not counting the server.
- Software rendering (no GPU required), single executable, no installation.

These figures come from the development machine (measured on 7.0; 7.1.0 to 7.1.5 have not been
measured again); they may vary with your configuration.

## Architecture

A Cargo workspace of four crates (≈ 65,000 lines of Rust, ≈ 6,600 lines of Slint user
interface):

| Crate | Role |
|---|---|
| `core` | Pure, testable logic: SSH/SFTP (`russh`), `ssh_config`, `known_hosts`, tunnels, backup, limits, security score. No `unsafe`. |
| `engine` | Application logic without a graphical interface: settings, terminal emulation, keyboard and mouse to bytes. Never depends on Slint. No `unsafe`. |
| `platform` | Everything that touches Windows: DPAPI, Windows Hello, DWM (transparency), clipboard, icon. The only place where `unsafe` is allowed. |
| `app` | User interface (Slint, software rendering), controllers, terminal drawing, translations. Builds `sentier.exe`. |

Main libraries: `tokio`, `russh`, `russh-sftp`, `alacritty_terminal`, `fontdue`,
`slint`, `zeroize`, `argon2`, `chacha20poly1305`. Every dependency is justified
(version, license, reason) in `REPRISE.md`, section 7.

## Installation

1. Download, from the [Releases](../../releases), `sentier-<version>-windows-x64.zip`
   (Intel or AMD PC, the most common case) or, from 7.1.0 on,
   `sentier-<version>-windows-arm64.zip` (ARM64 PC, **experimental**, see below).
2. Optional: verify the archive (SHA-256 hash and provenance attestation, from 7.1.0 on):
   see [Verifying a download](#verifying-a-download).
3. Extract it wherever you like.
4. Run `sentier.exe`. No installation is needed.

If Windows SmartScreen shows a warning on first launch (unsigned executable), choose
"More info", then "Run anyway".

If **Smart App Control** (Windows 11) is on, it may block the executable without
offering to run it (a message about an application control policy): a new unsigned
executable has no reputation with Microsoft yet. The setting is in Windows Security >
App & browser control; read Microsoft's documentation before turning it off. For a
quick trial without changing your Windows, `tools\sandbox-test.ps1` (in the repository
and the source archive) runs Sentier in Windows Sandbox, where Smart App Control is
turned off inside the Sandbox only.

**Where is the data?**
- Sentier uses your OpenSSH files in `%USERPROFILE%\.ssh\`.
- Its own settings are in `%APPDATA%\SshClient\`. The internal name `SshClient` is
  kept on purpose so that existing data is not broken.

## Verifying a download

From 7.1.0 on, each archive can be verified in two ways.

**1. SHA-256 hash** (Windows, PowerShell):

```powershell
Get-FileHash .\sentier-v7.1.5-windows-x64.zip -Algorithm SHA256
```

Compare the result with the matching line of `SHA256SUMS.txt`. On its own, this check
detects a damaged or modified file, but not a tampered `SHA256SUMS.txt`: the attestation
below covers that file too.

**2. Provenance attestation** (GitHub, signed through Sigstore), with the
[GitHub CLI](https://cli.github.com) (`gh`):

```powershell
gh attestation verify sentier-v7.1.5-windows-x64.zip --repo YOKO-9418/Sentier
```

Stricter variant, which requires the release workflow run on `main`:

```powershell
gh attestation verify sentier-v7.1.5-windows-x64.zip --repo YOKO-9418/Sentier `
  --signer-workflow YOKO-9418/Sentier/.github/workflows/release.yml --source-ref refs/heads/main
```

If `gh` asks for it, sign in first (`gh auth login`).

- **What it proves**: the file was produced by a GitHub Actions workflow of this
  repository (strict variant: `release.yml`, on `main`) and has not been modified since.
- **What it does not prove**: it is **not** an Authenticode signature; Windows does not
  read this attestation, so the SmartScreen warning may remain. It says nothing about the
  quality or safety of the code itself (see the transparency warning at the top of this
  document).
- Versions before 7.1.0 have neither an attestation nor `SHA256SUMS.txt`.

## Windows ARM64 (experimental)

**Status: experimental ARM64 version.** The code is built and tested for Windows
ARM64 (`aarch64-pc-windows-msvc`) by continuous integration. From 7.1.0 on, the Releases
provide a `sentier-<version>-windows-arm64.zip` archive, with the same content and form as
the x64 archive, built on a GitHub ARM64 runner (no cross-compilation); you can also build
from source (see [Building from source](#building-from-source)).

> ⚠️ **Warning.** The maintainer does not own any ARM device. The only validation is
> GitHub continuous integration: build, `clippy` and automated tests on a Windows 11
> ARM64 runner (`windows-11-arm`). There has been **no manual test on real hardware**
> and **no visual test of the user interface** (Windows 10 on ARM: not tested at all).
> Problems are possible: please report them in the [issues](../../issues).

Differences between ARM64 and x64:

| Difference | Explanation | Rationale |
|---|---|---|
| CET compatibility (`/CETCOMPAT`): **x64 only** | CET (shadow stack) makes the processor check every function return. | It is a hardware technology of Intel and AMD x86-64 processors, absent from ARM64: the option is applied on x64 only (`.cargo/config.toml`). |
| Control Flow Guard: **applied on both** | Checks indirect calls at run time. | Set for both targets; the `pe_flags` test requires the `GUARD_CF` flag on x64 and ARM64 (CI). |
| PAC / BTI (ARM-specific protections): **not enabled (uncertain point)** | PAC signs return addresses, BTI restricts jump targets. | The Rust option that enables them (`-Z branch-protection`) only exists in the *nightly* compiler, which is not used here; its support on Windows is not confirmed. Sentier's own code therefore does not benefit from them; Windows' own code may, independently of Sentier. |
| Building `ring` (SSH cryptography) | On ARM64, its C code and ARMv8 assembly are compiled by `clang`; on x64, by MSVC with bundled assembly objects. | Required by `ring`'s build script. Building for ARM64 therefore also needs LLVM/clang. |
| `curve25519-dalek` (Ed25519, X25519): AVX2 engine on x64, generic on ARM64 | The AVX2 vector engine only exists on x86-64. | Chosen automatically by the library. Performance impact **not measured**. |
| Windows import library | `windows_aarch64_msvc` instead of `windows_x86_64_msvc`. | Specific to each architecture; same version, same license. Together with the previous row, this is the only dependency difference. |

What is identical: the source code (no architecture-specific code in the project,
apart from the `pe_flags` test), hence the features and the project's security limits
(host key checking, DPAPI, Windows Hello, input bounds, etc.); the same automated tests
(`cargo test --locked`) pass on both architectures in CI. How Windows Hello, DPAPI or
on-screen rendering actually behave on an ARM device has not been checked.

## Known limitations

- Windows 10/11 x64; ARM64 experimental (see above); no Linux or macOS.
- No RSA keys, no `ProxyCommand`, no agent forwarding, no PuTTY format.
- Menu bar drawn by the application: no Alt+letter accelerators and no F10.
- Continuous integration (GitHub Actions) on every push to `main` and every pull
  request: `cargo fmt`, `clippy` and `cargo test` on `windows-latest` and
  `windows-11-arm`; the core (`core`) and the engine (`engine`) also on Linux x64 and ARM64; dependency check
  with `cargo deny` (security advisories, licenses, sources), also weekly and before
  every release. Hand tests (user interface, Windows Hello, measurements) remain manual.
- Full details: `REPRISE.md`, section 8.

## Building from source

Prerequisites: stable Rust (1.92 or later, required by Slint) with the MSVC toolchain
(`rustup`) and the Visual Studio C++ build tools.

```powershell
cargo build --release --locked
# or, for an executable with no embedded local path (release build):
powershell -NoProfile -ExecutionPolicy Bypass -File tools\build-release.ps1
```

Checks: `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`,
`cargo test --locked`.

The core (`core`) and the engine (`engine`), which have no user interface, also build and
test on Linux: `cargo test -p sshclient-core -p sshclient-engine --locked`. The application itself runs on Windows only.

ARM64: on a Windows ARM64 PC, use the `stable-aarch64-pc-windows-msvc` toolchain, the
Visual Studio ARM64 C++ tools and `clang` (LLVM) on the `PATH` (required by `ring`),
then `cargo build --release --locked`, or `tools\build-release.ps1 -Arch arm64` (executable
with no embedded local path; the toolchain must match the architecture, no
cross-compilation).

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
