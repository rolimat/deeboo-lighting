# Rust simulated time and fixtures

`light-core` is pure and deterministic: tests pass time in explicitly (microseconds, monotonic) and nothing reads a clock.

- One monotonic microsecond value feeds the core. Tests advance it by hand; never `sleep`.
- Helpers live in the test file that uses them (for example `ticks` and `feed` in `crates/light-core/tests/clock.rs`).
- At 125 BPM a pulse is exactly 20 000 us (24 PPQN); 100 BPM is 25 000 us. Assert BPM with a tolerance.
- DP 61 payloads from the `tuya-protocol` skill are fixed hex fixtures: encode and compare bytes, decode and round-trip.
- The scheduler is tested on a simulated timeline: assert spacing between messages, one command per message, and which updates are dropped.
- `unwrap`/`expect` are allowed in tests only.
