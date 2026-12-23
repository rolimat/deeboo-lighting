---
name: tuya-protocol
description: Use when encoding or decoding DP 61 segment paint commands, scheduling sends to the strip, using rustuya, or porting the Smart Life QR cloud login. Format, fixtures, measured limits.
---

# Tuya protocol

Spec §5.2-§5.5 (verified in the 2026-11-06 spike). Pure encoding and scheduling belong in `light-core`;
I/O in `src-tauri`. Pair with the `security` skill for anything network or secret related.

## Device and local connection
- Reference strip: JSK-P22, category `dd`, local protocol 3.3, 10 segments (9 visible pieces).
  It was Bluetooth-only until re-added in Smart Life on 2.4 GHz wifi; that changed its ID and key.
- Library `rustuya` 0.4.x (MIT, feature `tokio`): `Discovery` finds ID, IP, version, `productKey`;
  `Device::builder(id, key).address(ip).version(V3_3).connect()`; `set_value(dp, value)`; `listener()`.
- Build devices with `.auto_reconnect(false)`: only `strip::run` redials (strip accepts one LAN client, so rustuya's own
  redial raced ours and a refused redial looked like a bad key). A paint/identify failure or a resume redials with the
  saved config: 5 attempts, waits 0.5/1/2/4/8 s, then repaints. Only a first connection or exhausted retries report
  `KeyInvalid`/`Error`; Lights on retries from any failure. Nothing clears `strip.json` but the wizard saving a new one.
- Protocol 3.3 has no handshake: `wait_connected` succeeds against any device on port 6668, and it is unverified
  whether the strip answers a plain `query()`. So `connect_in` queries after each dial and gets a `Verdict`: `Ours`
  (decrypted reply with `dps`, no other `devId`), `Foreign` (names another device), `Rejected` (`watch_error()` set:
  decrypt/CRC/HMAC failure) or `Silent` (3 s, nothing). Saved `last_ip`: kept only on `Ours`; else the device is
  closed (one LAN client at a time) and discovery by ID runs. The device found by ID is accepted on `Ours` or `Silent`
  (the broadcast tied the ID to that IP); `Rejected` is `Auth`/`KeyInvalid`, `Foreign` is `NotFound`. A strip confirmed `Silent` by discovery is remembered in memory (id + IP, per session, `SilentCache`): later connects to that same IP accept `Silent` without discovery (`Rejected`/`Foreign` still fall through). A new IP is
  written to `strip.json` (re-read, `last_ip` only, 0600 helper) and kept in the task's config for redials.
- The cloud does not advertise the segment DP (only `switch_led`, `work_mode`, `colour_data`, `countdown`) but the strip uses it locally.
- `raw` DPs travel as base64 inside the JSON.

## DP 61 (`paint_colour_data`, raw)
```
Header:  00  MM  00  NN      version 0x00 | mode (0x01 colour; Smart Life uses 0x02, both work)
                             | effect 0x00 | NN = segment count (0x0a = 10)
Command: AA  HHHH SSSS VVVV  [SEL seg...]
         AA: 0x00 bucket (whole strip, no SEL) | 0x01 pencil | 0x02 eraser (HSV zero)
         H 0-360, S 0-1000, V 0-1000, 16-bit big-endian
         SEL = 0x80 | k, then k segment numbers (1-based)
```
White is `S=0, V=1000`.

## Fixtures (fixed test data, hex without spaces in tests)
| Action | Hex |
|---|---|
| Red bucket | `0001000a 00 0000 03e8 03e8` |
| Blue bucket | `0001000a 00 00f0 03e8 03e8` |
| Red pencil on 1,3,5,7,9 | `0001000a 01 0000 03e8 03e8 85 0103050709` |
| White pencil on 2,4,6,8,10 | `0001000a 01 0000 0000 03e8 85 020406080a` |
| Eraser on segment 8 (Smart Life) | `0002000a 02 0000 0000 0000 81 08` |

## Measured limits
- Only the FIRST command of each message applies; a second concatenated one is ignored.
  A scene with N distinct colours needs N messages.
- One message per change held up at 2, 4 and 8 changes/s (160 of 162 at 8/s).
- Two back-to-back messages per change at 2/s lost some and showed intermediate states and wrong order: space messages out.
- The strip acks in ~100 ms and reports new state in ~400 ms; when the change becomes visible is NOT measured.
- Whole-strip white / off (2026-12-08): every change applied at 240-500 ms spacing, state reported 270-390 ms after the send; at 125 and 180 ms it reported 4 and 7 of 12 (reports only: the user saw more changes than the strip reported; `MESSAGE_GAP_US` stays 125 ms).
- The strip task keeps `MESSAGE_GAP` (125 ms) before every write on the app's connection (paints, tail park, identify) through `Spaced`; the scheduler plans show paints with the same value. The engine sends no paints while an identify flash shows; `Core::after` repaints the scene when it ends; a Lights command ends the flash at once.
- `Scheduler::plan` sends at least `MIN_LEAD_US` (20 ms) before the step even with lead 0: a send at the next half pulse was dropped by that pulse's replan. The engine raises the lead to one MIDI tick and a quarter at the current tempo (the quarter is margin for clock jitter; below 125 BPM that is more than 20 ms), and `on_midi` sends what is already due before a pulse replans. The first message of a step is planned `lead` before it (never less than the floor); it goes out later only when the step is already due or closer than the lead (sent now) or when the gap from the previous send pushes it. Later messages follow at 125 ms intervals, so they land after the step only when the lead is shorter than the time they need (lead 300 ms, three messages: all three go out before the step).
- ICMP ping takes 1-2 s (wifi power saving); TCP is unaffected.
- Calm fades: one frame per half beat for up to 2 beats, each through `scene::diff` + `Scheduler::plan`; two-colour Build-up steps at 140 BPM rely on the drop rule
- M (`reported`) comes from the header byte seen when the user paints in Smart Life (the strip does not announce it).
  N (`segments`, the wired ones, N <= M) is chosen by the user; the controller may report more than are wired
  (e2e: M=10, N=8; Smart Life paints with header 10 and leaves 9-10 dark). `strip.json` holds both
  (`reported` defaults to `segments` in old files). The header always carries M; the strip task paints only
  1..=N (a bucket becomes a pencil on 1..=N), erases N+1..=M once on connect, and identify works on 1..=M.
  Engine and library work in N; the padding happens only in `strip.rs`.
  A new N (re-pair or wired stepper) resizes the saved library like `with_wired` (a copy goes to
  `library.json.pre-<old>seg` first); `Engine::set_preview` ignores a sequence that does not fit N.

## Smart Life QR login (port of `tuya-device-sharing-sdk` 0.2.15, MIT)
1. `POST https://apigw.iotbing.com/v1.0/m/life/home-assistant/qrcode/tokens?clientid=HA_3y9q4ak7g4ephrvke&usercode=<code>&schema=haauthorize`
   gives `result.qrcode` (the token).
2. Show a locally generated QR with text `tuyaSmart--qrLogin?token=<token>`; the user scans and confirms in Smart Life.
3. Poll `GET .../qrcode/tokens/<token>?clientid=...&usercode=...` (on a timer, with a deadline) until `success`:
   `access_token`, `refresh_token`, `uid`, `expire_time`, `terminal_id`, `endpoint`.
4. With that session: `GET /v1.0/m/life/users/homes`, then `GET /v1.0/m/life/ha/home/devices?homeId=...`
   (`id`, `name`, `category`, `product_name`, `local_key`, `online`). Parsed per device with optional fields: no id is skipped; a missing, null or non-16-byte `local_key` (hubs, sub-devices) lists the device as unusable (greyed out in the wizard), never an error; max 200 devices. These requests are AES-GCM encrypted and
   HMAC-SHA256 signed (key derived from a `requestId` and the `refresh_token`); port `_secret_generating`,
   `_restful_sign`, `_aes_gcm_encrypt`, `_aex_gcm_decrypt` from `tuya_sharing/customerapi.py` as they are.
5. Revoke the session (`POST /v1.0/m/token/terminal/expire`) and drop it from memory.

The Python flow worked twice with the real account; the Rust port (`crates/tuya-cloud`) paired the real strip through the app wizard in the v0.1.0 e2e test. If it does not work, stop and ask.
Accepted risk: it uses Home Assistant's app registration (`client_id`); Tuya could cut it off (plan B: manual key, phase 2).
