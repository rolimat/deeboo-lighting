---
name: security
description: Use when touching secrets, credentials, cloud login, LAN/network code, Tauri IPC or capabilities, CSP, config loading, dependencies, CI workflows, or reviewing any PR. Threat model and per-PR checklist.
---

# Security

Spec §12 (mandatory from the first task). Update the threat model when a new surface appears.

## Threat model
| Asset | Why it matters | Handling |
|---|---|---|
| Cloud session (`access_token`, `refresh_token`) | Whole Smart Life account: every device and key | Memory only; revoked when the wizard ends or is cancelled |
| `local_key` | Controls the strip from the LAN | Own file, mode 0600; never in logs, UI, exports, repo |
| User Code, QR token | Identify account and login session | Never stored; never logged; the User Code is a `SecretString` from the `wizard_start` boundary and the UI clears it from state once sent |
| Microphone audio | Room privacy | Memory only; never recorded or sent |
| Distributed app | Integrity | Verifiable release (SHA256SUMS + provenance) |

Attackers: another LAN device (fake discovery, tampered messages), tampered network responses, edited config
files, compromised dependencies, malicious webview content. Out of scope: malware already running as the user,
physical access. Accepted risk: Tuya 3.3 uses AES-ECB with a fixed key (weak, device-imposed).

## Checklist for every PR
Cloud and secrets
- [ ] HTTPS only, system TLS; hosts limited to `apigw.iotbing.com` and the allowlisted Tuya domains. The login
      `endpoint` is accepted only if `https` and on that allowlist; anything else is rejected.
- [ ] Timeouts and response size limits on every request.
- [ ] After reading the device list, the session is revoked (`POST /v1.0/m/token/terminal/expire`) and dropped
      from memory; same on cancel.
- [ ] Secrets are wrapped in `secrecy::SecretString` (or equivalent with `zeroize`): Debug/Display redacted, wiped on drop.
      UI shows the key masked.
- [ ] `CloudError::Api` text is capped (32 chars) and control-free before it can reach a log.
- [ ] Release workflow: attestation (`id-token`, `attestations`) and the third-party upload action (`contents: write`) run in separate jobs.
- [ ] No log contains key, tokens, User Code or QR token; a test checks this.
- [ ] `local_key` file is 0600 and separate from the library; the key never enters the JSON config.
- [ ] Settings file: `detectorByInput` (other audio inputs' detector values, at most 16, names checked like device names, `""` = System default) is rewritten by Rust on every save (`Settings::switch_input`); the UI's copy is ignored. Invalid, oversized, unreadable or non-UTF-8 files are kept as `.bad`.
Local network
- [ ] Connect only to RFC 1918 IPv4 in the Mac's own subnet.
- [ ] Discovery announcements count only when the ID matches the chosen strip.
- [ ] Network input is untrusted: size limits, errors instead of panics.
App and webview
- [ ] Webview loads only bundled files; strict CSP (no inline, no external origins). QR is generated locally.
- [ ] Every webview (editor and popover) is covered by the `navigation` plugin (`editor_window::navigation_guard`, one predicate `navigation_allowed`) allowing only `tauri://localhost` (Vite dev URL in debug builds); its native drop handler is off, so the UI cancels stray drops (`installDropGuard`).
- [ ] Minimal Tauri capabilities per window: own commands only; no shell, fs or http plugin exposed to JS.
      All network I/O happens in Rust.
  Closing the editor and quitting are held in Rust (`editor_flush.rs`): it prevents the close, emits `editor-flush` (no payload) at the editor window, and goes on when the editor calls `editor_flushed` (editor capability only) or after 2 s, once. So no webview has a window permission (`core:window:allow-destroy` is gone). Cmd+Q is our own menu item (`app_menu.rs`, macOS only), because the predefined Quit calls the native `terminate:`, which cannot be held. Tauri delivers a labelled event to every webview whose JS `listen` uses the default target: the popover must not listen for `editor-flush`, and the event must stay without payload.
- [ ] Every IPC input is validated in Rust: types, ranges (segments, DP 61 <= 255 bytes, steps, H/S/V, BPM), text lengths.
  Settings arrive as `patch_settings` (a partial object, untrusted): it is overlaid on the stored settings, re-parsed as `Settings` (unknown keys refused) and passed through `validate`, with a fixed error message; a refused patch changes neither memory nor disk.
- [ ] Config and library validated on load (schema version, limits). Invalid file: keep a copy, start with
      defaults, no data loss, no crash.
- [ ] No type holding a secret derives ts_rs::TS; the wire test proves wire.ts has no `key`, `token`, `secret`, `password` or `user_code`.
- [ ] MIDI parser accepts only the real-time clock bytes and ignores the rest.
Rust
- [ ] `#![forbid(unsafe_code)]` in our crates, except src-tauri (workspace lint `deny`): its one `#[allow(unsafe_code)]` is `mic_access` in `audio.rs`, the AVCaptureDevice microphone status call (`objc2-av-foundation`, macOS only, features `AVCaptureDevice` + `AVMediaFormat`). `scripts/check-unsafe.sh` (in `just lint`) enforces both. Any new unsafe needs the same justification; `clippy::unwrap_used` / `expect_used` denied outside tests.
- [ ] Property tests (`proptest`) for every parser: DP 61, MIDI, config, cloud responses.
macOS
- [ ] Hardened Runtime + App Sandbox with minimal entitlements (network client, network server for UDP discovery,
      audio input). Check early that the virtual MIDI port works in the sandbox; if not, stop and ask.
- [ ] No auto-updater. Info.plist has `NSMicrophoneUsageDescription` and `NSLocalNetworkUsageDescription`.
Supply chain and repo
- [ ] `cargo-deny` passes (advisories, licences, crates.io only, bans); `npm audit --audit-level=high` in CI;
      lockfiles committed, `npm ci`; minimal dependencies (UI runtime: `@tauri-apps/api` and `preact`, pinned).
- [ ] GitHub Actions pinned by commit SHA, read-only `permissions` by default, publish separate from build,
      no `pull_request_target`, Dependabot on.
- [ ] `gitleaks` clean (pre-commit and CI) and it actually scanned ("N commits scanned", N > 0 for `just lint`); the recipes fail closed when git cannot read the repo. Recordings, labels and dev keys are git-ignored.
- [ ] Acceptance session log scanned clean: the app logs to stderr via `env_logger` (no file), so capture with `RUST_LOG=debug "/Applications/Deeboo Lighting.app/Contents/MacOS/deeboo-lighting" 2> session.log` (the app is sandboxed: its data lives in the container), then `just log-scan session.log "$HOME/Library/Containers/com.deeboo.lighting/Data/Library/Application Support/com.deeboo.lighting/strip.json"` (the strip file lets it catch the bare local key, also with `"` or `\` in it). `log-scan.sh` ignores `[REDACTED]` and fails closed (exit 2) if grep errors. `session.log` is git-ignored.
- [ ] `/security-review` run before each release.

Dev-only key loading via environment variable exists only in debug builds and has no UI.
