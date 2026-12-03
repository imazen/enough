# Changelog

[![commits since latest release](https://img.shields.io/github/commits-since/imazen/enough/latest?style=flat-square)](https://github.com/imazen/enough/releases)

## [Unreleased]

### QUEUED BREAKING CHANGES

<!-- Breaks that ship together in the next leading-digit bump (0.5 for enough
and almost-enough). None queued. -->

### Changed

- `enough-tokio`: require `tokio-util` 0.7.20 (`tokio` 1.54.1 in dev/tests); workspace `zenbench` 0.1.11; `dev/cancel-latency` pins `imgref` 1.12.3 and `rgb` 0.8.53

## enough

### [0.4.5] - 2026-10-07

#### Added

- `AsStopReason`: the `StopReason` an error represents, if any; `StopReason` implements it (bec4d97)
- `live()` on `dyn Stop` and its `+ Send` / `+ Send + Sync` forms: the stop, or `None` if it can never stop, for checking a `&dyn Stop` in a hot loop (dad921a)

#### Changed

- `Stop::check`, `should_stop` and the forwarding impls are `#[track_caller]`, so an instrumented stop can attribute a poll to its call site; no signature change (b001c57)
- The crates.io page is this crate's own README, whose examples compile as doctests, instead of the workspace README (215eba5, 5b8315d, a41e666)

## almost-enough

### [0.4.5] - 2026-10-07

#### Added

- `PollMeter<S>` behind the opt-in `poll-meter` feature: per-call-site histograms of the gaps between polls, flagging slow gaps and poll storms; `StopExt::metered()` wraps any stop (2cf31e3, b001c57)
- `DebouncedTimeout::clear_calibration()`: the next two checks read the clock and set how often it is read; calibration, at creation too, now times two consecutive checks (51538ff)

#### Changed

- `cancel()` is a Release swap and `is_cancelled()` an Acquire load on `Stopper`, `StopSource`, `ChildStopper` and `SyncStopper`, so a thread whose `is_cancelled()` returns true sees what was written before the cancel it observed; checks are unchanged (c83e10f)
- `ChildStopper` walks `ChildStopper` parents without a vtable call per level; each node is 8 bytes larger (fbfda19)
- `StopToken` drops its `SyncStopper` arm, so `check` is two branches instead of a jump table on x86-64 (56fa9e1)
- `BoxedStop` wraps a `StopToken` and takes its fast paths; still not `Clone` (2ad31b7)
- `StopToken::from_arc(Arc<Stopper>)` checks the flag directly, as `StopToken::new` does; an `Arc<SyncStopper>` stays behind the vtable (592dae7)
- `PollMeter` looks call sites up by `Location` address: 693 → 308 instructions per poll (61b7ed1)
- README: library functions take `Option<&dyn Stop>`, or a `StopToken` to store or thread the stop, instead of `impl Stop`; one line on each type to reach for (c1ee6e2)
- Requires `enough` 0.4.5 (52b816b)

#### Deprecated

- `BoxedStop` and `StopExt::into_boxed`, in favor of `StopToken` and `into_token()` (f0066bf)

#### Fixed

- `alloc` turns on `enough`'s `alloc`, so `Box<dyn Stop>` and `Arc<dyn Stop>` are stops in a build that uses only almost-enough (861f615, 321f96a)
- `DebouncedTimeout` reads the clock at least every 64 checks, so a slowdown can no longer make it stop seconds to a minute late; once one thread sharing it times out, every later check stops (6a1e755)
- Docs: `WithTimeout` states its per-check clock read, `DebouncedTimeout`'s calibration is described, and every README example compiles (fb8d696, b57d62f)

## enough-tokio

### [0.5.1] - 2026-10-07

#### Changed

- A `TokioStop` checked more than 32 times registers a waker and from then on checks an atomic flag instead of locking the token: 47 → 15 instructions per check through `&dyn Stop`; `size_of::<TokioStop>()` is 40 bytes, was 8 (81158eb)
- Requires `tokio-util` 0.7.19 and `enough` 0.4.5 (7a08e06, 52b816b)
- README: the library example takes `Option<&dyn Stop>` instead of `impl Stop` (c1ee6e2)

#### Fixed

- README: the dependencies a consumer needs, with versions that exist (95f041a, 52b816b)

## enough-ffi

### [0.4.1] - 2026-10-07

#### Changed

- `enough_cancellation_cancel` is a Release swap and `enough_cancellation_is_cancelled` an Acquire load; `enough_token_is_cancelled` stays a Relaxed load (c83e10f)
- Requires `enough` 0.4.5 (52b816b)

#### Fixed

- README: `FfiCancellationToken::from_ptr`'s real signature and contracts, a C example, and which call is the Acquire query (95f041a, c83e10f)

## Workspace

### 2026-10-07 (with the releases above)

- `dev/cancel-latency`: harness that drives every zen codec through `PollMeter` (208af9a, 9e1231a, e587976)
- Measurement records under `benchmarks/` for the changes above (81158eb, 20b2968)
- Versioned public-API snapshots at `docs/public-api/<crate>.txt` (55a0713, 406f58c)
- CI runs the `poll-meter` tests and the cancel-handoff tests under Miri over 8 seeds (66dc6c9, c83e10f)
- README: rewritten as the GitHub landing page, without the criterion-era performance claims (43640b1, cd0bc68, bd674e8, f1252d2); libraries take `Option<&dyn Stop>` or a `StopToken` (c1ee6e2)
