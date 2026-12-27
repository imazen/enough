# Cooperative cancellation without a dependency

A TIFF reader receives a cancellation check for one operation and needs to
lend it to a fax decoder for each strip. The reader may have only a reference
to a callback owned by the application. **Borrow the check for each call**
so the reader can forward it and reuse the decoder for the next job.

If you can depend on `enough`, accept `&dyn enough::Stop` directly.
Otherwise copy [zerodep.rs](tests/test-or-do-this/src/zerodep.rs) and
declare `pub mod zerodep;`. It uses only `core`. It needs no allocator,
atomics or runtime. The `core::error::Error` implementation requires Rust
1.81 or later. The examples import the copy from our test crate.

| Where the check lives | What the container needs |
| --- | --- |
| A method argument, `&dyn Cancellation` or `&dyn Stop` | No cancellation lifetime |
| A borrowed field, even inside `Option` | A lifetime such as `Decoder<'a>` |
| An owned `CancelHandle` or `almost_enough::StopToken` | A source that satisfies `'static` |

## Borrow for one operation

Rust uses distinct names for the two entry points. Offer `decode(data)` and
`decode_with_cancel(data, check)`. Both call one implementation that takes
`Option<&dyn Cancellation>`. Dynamic dispatch keeps the callback type out
of the decoding loop. A closure that returns `Result<(), CancelReason>`
implements `Cancellation` automatically.

```rust
use core::cell::Cell;
use test_or_do_this::{Decoder, DecodeError, zerodep::CancelReason};

let decoder = Decoder;
{
    let expired = Cell::new(false);
    let check = || {
        if expired.get() { Err(CancelReason::TimedOut) } else { Ok(()) }
    };
    assert_eq!(decoder.decode_with_cancel(&[1], &check), Ok(vec![2]));
    expired.set(true);
    assert_eq!(decoder.decode_with_cancel(&[1], &check),
               Err(DecodeError::Stopped(CancelReason::TimedOut)));
}
// The callback and its state are gone. The decoder is still usable.
assert_eq!(decoder.decode(&[2]), Ok(vec![3]));
```

The [example decoder](tests/test-or-do-this/src/lib.rs) checks before
allocating and once per 1,024 input bytes. Choose an interval that bounds the
work between checks. A few compressed bytes can expand to a very long row.
Check inside costly rows and during finalization. For streaming operations,
pass the check again to each call that does work, including a constructor
that reads input. A one-shot function should forward it through every step.

`may_cancel()` defaults to true. Return false only if the check can **never**
fire. A clear flag may change. Evaluate this hint once per call so the next
call can supply a different check.

## Storing a borrow adds a lifetime

A stored reference must stay valid while the decoder uses it. A reader that
owns that decoder carries the same constraint, even when the field is private.

```rust
use test_or_do_this::zerodep::{CancelReason, Cancellation};

struct FaxDecoder<'a> {
    cancel: &'a dyn Cancellation,
}

struct TiffReader<'a> {
    fax: FaxDecoder<'a>,
}

fn reader(cancel: &dyn Cancellation) -> TiffReader<'_> {
    TiffReader { fax: FaxDecoder { cancel } }
}

let check = || Err(CancelReason::Cancelled);
let tiff = reader(&check);
assert_eq!(tiff.fax.cancel.check_cancel(), Err(CancelReason::Cancelled));
```

The reader cannot use a check after its owner goes out of scope. This
example fails even though the callback itself captures nothing.

```compile_fail,E0597
use test_or_do_this::zerodep::Cancellation;

struct Reader<'a> {
    cancel: &'a dyn Cancellation,
}

let reader;
{
    let check = || Ok(());
    reader = Reader { cancel: &check };
}
reader.cancel.check_cancel().unwrap();
```

If you want to bind a check once for a series of calls, put the borrow on
a short-lived session. The reusable decoder can stay independent of it.

```rust
use test_or_do_this::{Decoder, DecodeError, zerodep::Cancellation};

struct Session<'a> {
    decoder: &'a Decoder,
    cancel: &'a dyn Cancellation,
}

impl Session<'_> {
    fn strip(&self, data: &[u8]) -> Result<Vec<u8>, DecodeError> {
        self.decoder.decode_with_cancel(data, self.cancel)
    }
}

let decoder = Decoder;
let check = || Ok(());
let session = Session { decoder: &decoder, cancel: &check };
assert_eq!(session.strip(&[1]), Ok(vec![2]));
assert_eq!(session.strip(&[2]), Ok(vec![3]));
```

## Does `enough` remove that lifetime?

No. `dyn Stop` erases the concrete type. The reference still borrows its
source. Even `stop.live()` returns a borrow, filtering out checks that can
never fire.

```rust
use enough::{Stop, Unstoppable};

struct Reader<'a> {
    stop: Option<&'a dyn Stop>,
}

fn reader(stop: &dyn Stop) -> Reader<'_> {
    Reader { stop: stop.live() }
}

assert!(reader(&Unstoppable).stop.is_none());
```

`almost_enough::StopToken::new` requires `T: Stop + 'static`. A parent
cannot turn an arbitrary `&dyn Stop` into an owned token. The compiler
rejects this conversion because the reference could escape its caller.

```compile_fail,E0521
use almost_enough::StopToken;
use enough::Stop;

fn keep(stop: &dyn Stop) -> StopToken {
    StopToken::new(stop)
}
```

Likewise, `move` moves a captured reference with its original lifetime.
An `Arc` can own a closure that borrows data, but then the type still
carries that lifetime, as in `Arc<dyn Fn() + 'a>`.

```compile_fail,E0521
use test_or_do_this::{cancel_handle::CancelHandle, zerodep::Cancellation};

fn keep(check: &(dyn Cancellation + Sync)) -> CancelHandle {
    CancelHandle::new(move || check.check_cancel())
}
```

## Own a handle when the job must outlive the call

If the caller owns a `Stopper`, it can supply a clone **before** handing
out a borrowed trait object. Both handles observe the same flag. The stored
token has no lifetime parameter. Here `'static` means the value contains
no short-lived borrows. You can still drop it at any time.

```rust
use almost_enough::{Stopper, StopToken};
use enough::{Stop, StopReason};

struct Job {
    stop: StopToken,
}

let source = Stopper::new();
let job = Job { stop: StopToken::new(source.clone()) };
assert_eq!(job.stop.check(), Ok(()));
source.cancel();
assert_eq!(job.stop.check(), Err(StopReason::Cancelled));
```

For the dependency-free equivalent, copy the optional
[cancel_handle.rs](tests/test-or-do-this/src/cancel_handle.rs) alongside
`zerodep.rs` and declare `pub mod cancel_handle;`. It uses `alloc` and
pointer atomics. `CancelHandle::new` takes a `Send + Sync + 'static`
callback and allocates once. A clone shares the callback through `Arc`.
`none()` allocates nothing. Borrow the handle through the same API.

```rust
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use test_or_do_this::{Decoder, DecodeError, cancel_handle::CancelHandle, zerodep::CancelReason};

let flag = Arc::new(AtomicBool::new(false));
let handle = CancelHandle::from_atomic(flag.clone());
flag.store(true, Ordering::Relaxed);
assert_eq!(Decoder.decode_with_cancel(&[1], &handle),
           Err(DecodeError::Stopped(CancelReason::Cancelled)));
```

## Bridge both ways without losing timeouts

Keep [the adapters](tests/test-or-do-this/src/bridge.rs) in the crate that
knows both interfaces. A parent with `stop: &dyn Stop` can pass
`&FromParent(stop)` directly to `decode_with_cancel`. The reverse adapter
`ToParent` borrows `&(dyn Cancellation + Sync)` because `Stop` requires
`Send + Sync`. Only that direction needs the extra bound. A synchronous
decoder can accept the local `Cell` example above.

Forward `check()` to `check_cancel()` or vice versa and map both reasons.
Forward `may_stop()` and `may_cancel()` too. The adapters treat an unknown
future reason as cancellation so work still stops. A boolean check such as
`check().is_err()` collapses timeouts into cancellation. Use `from_flag`
or `FnStop` only when that distinction is irrelevant.

If you copied an earlier version, the owned `StopCheck` is now
`CancelHandle`. Its `StopReason` is now `CancelReason`. Bring
`Cancellation` into scope for `check_cancel()` and `may_cancel()`.

Run `cargo test -p test-or-do-this` to check this guide, including the three
examples that must fail to compile, and the standalone and adapter tests.
