#![doc = include_str!("../../../ZERO-DEP.md")]
#![forbid(unsafe_code)]

pub mod cancel_handle;
pub mod zerodep;

#[cfg(test)]
mod bridge;

use zerodep::{CancelReason, Cancellation};

/// Errors from the example decoder.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DecodeError {
    Stopped(CancelReason),
    Empty,
    Allocation,
}

impl From<CancelReason> for DecodeError {
    fn from(r: CancelReason) -> Self {
        Self::Stopped(r)
    }
}

/// A mock decoder that adds one to each byte. No cancellation state is stored.
pub struct Decoder;

impl Decoder {
    pub fn decode(&self, data: &[u8]) -> Result<Vec<u8>, DecodeError> {
        self.decode_inner(data, None)
    }

    pub fn decode_with_cancel(
        &self,
        data: &[u8],
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>, DecodeError> {
        self.decode_inner(data, Some(cancel))
    }

    fn decode_inner(
        &self,
        data: &[u8],
        cancel: Option<&dyn Cancellation>,
    ) -> Result<Vec<u8>, DecodeError> {
        if data.is_empty() {
            return Err(DecodeError::Empty);
        }
        let cancel = cancel.filter(|c| c.may_cancel());
        let mut out = Vec::new();
        for chunk in data.chunks(1024) {
            if let Some(c) = cancel {
                c.check_cancel()?;
            }
            if out.is_empty() {
                out.try_reserve_exact(data.len())
                    .map_err(|_| DecodeError::Allocation)?;
            }
            out.extend(chunk.iter().map(|b| b.wrapping_add(1)));
        }
        Ok(out)
    }
}

// The owned variant stores the handle and lends it to each call.
#[cfg(test)]
use cancel_handle::CancelHandle;

#[cfg(test)]
struct OwnedDecoder(CancelHandle);

#[cfg(test)]
impl OwnedDecoder {
    fn new(check: CancelHandle) -> Self {
        Self(check)
    }

    fn decode(&self, data: &[u8]) -> Result<Vec<u8>, DecodeError> {
        Decoder.decode_with_cancel(data, &self.0)
    }
}

// ---------------------------------------------------------------------
// Standalone tests — the pattern works with nothing else in scope.
// ---------------------------------------------------------------------

#[cfg(test)]
mod standalone {
    use super::*;
    use core::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    #[test]
    fn none_passes_through() {
        let decoder = OwnedDecoder::new(CancelHandle::none());
        let data = vec![0u8; 10_000];
        assert_eq!(decoder.decode(&data).unwrap().len(), 10_000);
    }

    #[test]
    fn none_is_default() {
        let default: CancelHandle = Default::default();
        assert!(default.check_cancel().is_ok());
        assert!(!default.may_cancel());
    }

    #[test]
    fn none_is_const() {
        const NONE: CancelHandle = CancelHandle::none();
        assert!(NONE.check_cancel().is_ok());
    }

    #[test]
    fn from_flag_always_false() {
        let decoder = OwnedDecoder::new(CancelHandle::from_flag(|| false));
        let data = vec![0u8; 10_000];
        assert_eq!(decoder.decode(&data).unwrap().len(), 10_000);
    }

    #[test]
    fn from_flag_always_true_reports_cancelled() {
        let decoder = OwnedDecoder::new(CancelHandle::from_flag(|| true));
        let data = vec![0u8; 10_000];
        assert_eq!(
            decoder.decode(&data).unwrap_err(),
            DecodeError::Stopped(CancelReason::Cancelled)
        );
    }

    #[test]
    fn new_with_explicit_reason() {
        let decoder = OwnedDecoder::new(CancelHandle::new(|| Err(CancelReason::TimedOut)));
        let data = vec![0u8; 10_000];
        assert_eq!(
            decoder.decode(&data).unwrap_err(),
            DecodeError::Stopped(CancelReason::TimedOut)
        );
    }

    #[test]
    fn from_atomic_bridge() {
        let flag = Arc::new(AtomicBool::new(false));
        let stop = CancelHandle::from_atomic(flag.clone());
        let decoder = OwnedDecoder::new(stop);
        let data = vec![0u8; 10_000];

        assert!(decoder.decode(&data).is_ok());

        flag.store(true, Ordering::Relaxed);
        assert_eq!(
            decoder.decode(&data).unwrap_err(),
            DecodeError::Stopped(CancelReason::Cancelled)
        );
    }

    #[test]
    fn from_atomic_clone_shares_state() {
        let flag = Arc::new(AtomicBool::new(false));
        let stop = CancelHandle::from_atomic(flag.clone());
        let clone = stop.clone();

        assert!(stop.check_cancel().is_ok());
        assert!(clone.check_cancel().is_ok());

        flag.store(true, Ordering::Relaxed);
        assert!(stop.check_cancel().is_err());
        assert!(clone.check_cancel().is_err());
    }

    #[test]
    fn question_mark_ergonomics() {
        fn worker(stop: &CancelHandle) -> Result<(), DecodeError> {
            for _ in 0..1000 {
                stop.check_cancel()?;
            }
            Ok(())
        }

        assert!(worker(&CancelHandle::none()).is_ok());

        let always = CancelHandle::from_flag(|| true);
        assert_eq!(
            worker(&always).unwrap_err(),
            DecodeError::Stopped(CancelReason::Cancelled)
        );
    }

    #[test]
    fn cancel_handle_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<CancelHandle>();
        assert_send_sync::<CancelReason>();
    }

    #[test]
    fn cancel_handle_is_clone_via_arc() {
        let flag = Arc::new(AtomicBool::new(false));
        let stop = CancelHandle::from_atomic(flag.clone());

        let clone1 = stop.clone();
        let clone2 = stop.clone();

        assert!(clone1.check_cancel().is_ok());
        assert!(clone2.check_cancel().is_ok());

        flag.store(true, Ordering::Relaxed);
        assert!(stop.check_cancel().is_err());
        assert!(clone1.check_cancel().is_err());
        assert!(clone2.check_cancel().is_err());
    }

    #[test]
    fn cancel_handle_clone_crosses_thread_spawn() {
        use std::thread;

        let flag = Arc::new(AtomicBool::new(false));
        let stop = CancelHandle::from_atomic(flag.clone());

        let stop_bg = stop.clone();
        let data = Arc::new(vec![0u8; 1_000_000]);
        let data_bg = Arc::clone(&data);

        let handle = thread::spawn(move || {
            let decoder = OwnedDecoder::new(stop_bg);
            for _ in 0..10_000 {
                match decoder.decode(&data_bg[..100]) {
                    Ok(_) => continue,
                    Err(DecodeError::Stopped(r)) => return Err(r),
                    Err(e) => panic!("unexpected: {:?}", e),
                }
            }
            Ok(())
        });

        flag.store(true, Ordering::Relaxed);
        assert_eq!(handle.join().unwrap(), Err(CancelReason::Cancelled));
    }

    #[test]
    fn stored_in_struct_without_lifetime() {
        fn take_decoder(_: OwnedDecoder) {}
        fn return_decoder() -> OwnedDecoder {
            OwnedDecoder::new(CancelHandle::none())
        }
        take_decoder(return_decoder());
    }

    #[test]
    fn may_cancel_semantics() {
        assert!(!CancelHandle::none().may_cancel());
        assert!(CancelHandle::from_flag(|| false).may_cancel());
        assert!(CancelHandle::from_flag(|| true).may_cancel());
        assert!(CancelHandle::new(|| Ok(())).may_cancel());
        assert!(CancelHandle::new(|| Err(CancelReason::Cancelled)).may_cancel());
        assert!(CancelHandle::from_atomic(Arc::new(AtomicBool::new(false))).may_cancel());
    }

    #[test]
    fn maybe_none_is_none() {
        let stop = CancelHandle::maybe(None::<fn() -> Result<(), CancelReason>>);
        assert!(!stop.may_cancel());
    }

    #[test]
    fn maybe_flag_none_is_none() {
        let stop = CancelHandle::maybe_flag(None::<fn() -> bool>);
        assert!(!stop.may_cancel());
    }

    #[test]
    fn debug_impl_reports_may_cancel() {
        let dbg_none = format!("{:?}", CancelHandle::none());
        assert!(dbg_none.contains("false"));

        let dbg_some = format!("{:?}", CancelHandle::from_flag(|| false));
        assert!(dbg_some.contains("true"));
    }

    #[test]
    fn stop_reason_impls_core_error() {
        fn assert_error<T: core::error::Error>() {}
        assert_error::<CancelReason>();

        let r: CancelReason = CancelReason::Cancelled;
        let e: &dyn core::error::Error = &r;
        assert!(e.source().is_none());
    }

    #[test]
    fn stop_reason_display() {
        assert_eq!(
            format!("{}", CancelReason::Cancelled),
            "operation cancelled"
        );
        assert_eq!(format!("{}", CancelReason::TimedOut), "operation timed out");
    }

    #[test]
    fn stop_reason_match_directly() {
        #[allow(unreachable_patterns)]
        fn classify(r: CancelReason) -> &'static str {
            match r {
                CancelReason::Cancelled => "cancelled",
                CancelReason::TimedOut => "timed_out",
                _ => "unknown",
            }
        }
        assert_eq!(classify(CancelReason::Cancelled), "cancelled");
        assert_eq!(classify(CancelReason::TimedOut), "timed_out");
    }
}

// ---------------------------------------------------------------------
// Forward adapter: an `enough` user calls a `zerodep` library.
// ---------------------------------------------------------------------

#[cfg(test)]
mod forward_adapter {
    use super::*;
    use almost_enough::{Stop, Stopper, TimeoutExt, Unstoppable};

    use almost_enough::StopReason as EReason;
    use zerodep::CancelReason as ZReason;

    #[allow(unreachable_patterns)]
    fn map_reason(r: EReason) -> ZReason {
        match r {
            EReason::Cancelled => ZReason::Cancelled,
            EReason::TimedOut => ZReason::TimedOut,
            _ => ZReason::Cancelled,
        }
    }

    #[test]
    fn unstoppable_collapses_to_none() {
        let stop = Unstoppable;
        // Unstoppable is Copy/zero-sized, so the closure is trivial.
        // For Stopper (which needs a clone), use .then(|| { ... }).
        fn never() -> bool {
            false
        }
        let check = CancelHandle::maybe_flag(stop.may_stop().then_some(never as fn() -> bool));
        assert!(!check.may_cancel());

        let decoder = OwnedDecoder::new(check);
        let data = vec![0u8; 10_000];
        assert!(decoder.decode(&data).is_ok());
    }

    #[test]
    fn stopper_bridges_via_maybe_flag() {
        let stop = Stopper::new();
        let check = CancelHandle::maybe_flag(stop.may_stop().then(|| {
            let s = stop.clone();
            move || s.should_stop() // enough's should_stop
        }));
        assert!(check.may_cancel());

        let decoder = OwnedDecoder::new(check);
        let data = vec![0u8; 10_000];
        assert!(decoder.decode(&data).is_ok());

        stop.cancel();
        assert_eq!(
            decoder.decode(&data).unwrap_err(),
            DecodeError::Stopped(ZReason::Cancelled)
        );
    }

    #[test]
    fn reason_preserving_bridge_from_enough() {
        let stop = Stopper::new();
        let timed = stop
            .clone()
            .with_timeout(core::time::Duration::from_secs(60));
        let check = CancelHandle::maybe(timed.may_stop().then(|| {
            let t = timed.clone();
            move || t.check().map_err(map_reason)
        }));

        let decoder = OwnedDecoder::new(check);
        let data = vec![0u8; 10_000];

        assert!(decoder.decode(&data).is_ok());

        stop.cancel();
        assert_eq!(
            decoder.decode(&data).unwrap_err(),
            DecodeError::Stopped(ZReason::Cancelled),
        );
    }

    #[test]
    fn reason_preserving_bridge_timed_out() {
        use std::thread;
        use std::time::Duration;

        let stop = Stopper::new();
        let timed = stop.clone().with_timeout(Duration::from_millis(1));
        let check = CancelHandle::maybe(timed.may_stop().then(|| {
            let t = timed.clone();
            move || t.check().map_err(map_reason)
        }));

        let decoder = OwnedDecoder::new(check);
        let data = vec![0u8; 10_000];

        thread::sleep(Duration::from_millis(10));

        assert_eq!(
            decoder.decode(&data).unwrap_err(),
            DecodeError::Stopped(ZReason::TimedOut),
        );
    }

    #[test]
    fn forward_adapter_clone_preserves_state() {
        let stopper = Stopper::new();
        let stopper_c = stopper.clone();
        let check = CancelHandle::from_flag(move || stopper_c.should_stop());

        let clone_a = check.clone();
        let clone_b = check.clone();
        let clone_of_clone = clone_a.clone();

        assert!(check.check_cancel().is_ok());
        assert!(clone_a.check_cancel().is_ok());
        assert!(clone_b.check_cancel().is_ok());
        assert!(clone_of_clone.check_cancel().is_ok());

        stopper.cancel();

        assert!(check.check_cancel().is_err());
        assert!(clone_a.check_cancel().is_err());
        assert!(clone_b.check_cancel().is_err());
        assert_eq!(clone_of_clone.check_cancel(), Err(ZReason::Cancelled));
    }

    #[test]
    fn forward_adapter_clones_fan_out_to_threads() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::thread;
        use std::time::Duration;

        let stopper = Stopper::new();
        let stopper_c = stopper.clone();
        let check = CancelHandle::from_flag(move || stopper_c.should_stop());

        let observed = Arc::new(AtomicUsize::new(0));
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let check_c = check.clone();
                let observed = Arc::clone(&observed);
                thread::spawn(move || {
                    while check_c.check_cancel().is_ok() {
                        thread::yield_now();
                    }
                    assert_eq!(check_c.check_cancel(), Err(ZReason::Cancelled));
                    observed.fetch_add(1, Ordering::Relaxed);
                })
            })
            .collect();

        thread::sleep(Duration::from_millis(10));
        stopper.cancel();

        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(observed.load(Ordering::Relaxed), 8);
    }

    #[test]
    fn forward_bridge_crosses_threads() {
        use std::sync::Arc;
        use std::thread;

        let stop = Stopper::new();
        let stop_c = stop.clone();
        let check = CancelHandle::from_flag(move || stop_c.should_stop());
        let decoder = Arc::new(OwnedDecoder::new(check));
        let data = Arc::new(vec![0u8; 1_000_000]);

        let decoder_bg = Arc::clone(&decoder);
        let data_bg = Arc::clone(&data);
        let handle = thread::spawn(move || {
            for _ in 0..10_000 {
                match decoder_bg.decode(&data_bg[..100]) {
                    Ok(_) => continue,
                    Err(DecodeError::Stopped(r)) => return Err(r),
                    Err(e) => panic!("unexpected: {:?}", e),
                }
            }
            Ok(())
        });

        stop.cancel();
        assert_eq!(handle.join().unwrap(), Err(ZReason::Cancelled));
    }
}

// ---------------------------------------------------------------------
// Reverse adapter: a `zerodep` user calls an `enough`-using library.
// ---------------------------------------------------------------------

#[cfg(test)]
mod reverse_adapter {
    use super::CancelHandle;
    use super::zerodep::{CancelReason as ZReason, Cancellation};
    use almost_enough::StopReason as EReason;
    use almost_enough::{FnStop, Stop, StopToken, Unstoppable};

    #[allow(unreachable_patterns)]
    fn map_reason(r: ZReason) -> EReason {
        match r {
            ZReason::Cancelled => EReason::Cancelled,
            ZReason::TimedOut => EReason::TimedOut,
            _ => EReason::Cancelled,
        }
    }

    fn enough_decode(data: &[u8], stop: impl Stop) -> Result<Vec<u8>, EReason> {
        let mut out = Vec::with_capacity(data.len());
        for (i, chunk) in data.chunks(64).enumerate() {
            if i % 16 == 0 {
                stop.check()?;
            }
            out.extend_from_slice(chunk);
        }
        Ok(out)
    }

    struct ReasonPreserving(CancelHandle);
    impl Stop for ReasonPreserving {
        fn check(&self) -> Result<(), EReason> {
            self.0.check_cancel().map_err(map_reason)
        }
    }

    /// may_stop()-aware bridge: CancelHandle → StopToken.
    /// Preserves None ↔ Unstoppable round trip.
    fn to_enough_stop(stop: &CancelHandle) -> StopToken {
        if stop.may_cancel() {
            StopToken::new(ReasonPreserving(stop.clone()))
        } else {
            StopToken::new(Unstoppable)
        }
    }

    #[test]
    fn zerodep_user_bridges_cancel_handle_to_enough() {
        use core::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        let flag = Arc::new(AtomicBool::new(false));
        let my_stop = CancelHandle::from_atomic(flag.clone());
        let data = vec![0u8; 10_000];

        let stop_c = my_stop.clone();
        let bridged = FnStop::new(move || stop_c.check_cancel().is_err());
        assert!(enough_decode(&data, &bridged).is_ok());

        flag.store(true, Ordering::Relaxed);
        let stop_c = my_stop.clone();
        let bridged = FnStop::new(move || stop_c.check_cancel().is_err());
        assert_eq!(
            enough_decode(&data, &bridged).unwrap_err(),
            EReason::Cancelled
        );
    }

    #[test]
    fn reverse_adapter_helper_function() {
        use core::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        let flag = Arc::new(AtomicBool::new(false));
        let my_stop = CancelHandle::from_atomic(flag.clone());

        let data = vec![0u8; 10_000];
        let token = to_enough_stop(&my_stop);
        assert!(token.may_stop());
        assert!(enough_decode(&data, &token).is_ok());

        flag.store(true, Ordering::Relaxed);
        assert_eq!(
            enough_decode(&data, to_enough_stop(&my_stop)).unwrap_err(),
            EReason::Cancelled
        );
    }

    #[test]
    fn reverse_adapter_none_preserves_may_stop() {
        let none = CancelHandle::none();
        assert!(!none.may_cancel());

        let token = to_enough_stop(&none);
        assert!(!token.may_stop());
        assert!(token.check().is_ok());
    }

    #[test]
    fn reason_preserving_reverse_adapter() {
        let my_stop = CancelHandle::new(|| Err(ZReason::TimedOut));
        let bridged = ReasonPreserving(my_stop);
        let data = vec![0u8; 10_000];
        assert_eq!(
            enough_decode(&data, &bridged).unwrap_err(),
            EReason::TimedOut
        );
    }

    #[test]
    fn reverse_adapter_fnstop_is_clone_when_closure_captures_cancel_handle() {
        use core::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        fn assert_clone<T: Clone>(_: &T) {}

        let flag = Arc::new(AtomicBool::new(false));
        let my_stop = CancelHandle::from_atomic(flag.clone());

        let stop_c = my_stop.clone();
        let bridged = FnStop::new(move || stop_c.check_cancel().is_err());

        assert_clone(&bridged);

        let bridged_clone = bridged.clone();
        let bridged_clone2 = bridged.clone();

        assert!(!bridged.should_stop());
        assert!(!bridged_clone.should_stop());
        assert!(!bridged_clone2.should_stop());

        flag.store(true, Ordering::Relaxed);

        assert!(bridged.should_stop());
        assert!(bridged_clone.should_stop());
        assert!(bridged_clone2.should_stop());
    }

    #[test]
    fn reverse_adapter_fnstop_clones_fan_out_to_threads() {
        use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::sync::Arc;
        use std::thread;
        use std::time::Duration;

        let flag = Arc::new(AtomicBool::new(false));
        let my_stop = CancelHandle::from_atomic(flag.clone());

        let stop_c = my_stop.clone();
        let bridged = FnStop::new(move || stop_c.check_cancel().is_err());

        let observed = Arc::new(AtomicUsize::new(0));
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let b = bridged.clone();
                let observed = Arc::clone(&observed);
                thread::spawn(move || {
                    let data = vec![0u8; 100];
                    loop {
                        match enough_decode(&data, &b) {
                            Ok(_) => thread::yield_now(),
                            Err(EReason::Cancelled) => {
                                observed.fetch_add(1, Ordering::Relaxed);
                                return;
                            }
                            Err(other) => panic!("unexpected: {:?}", other),
                        }
                    }
                })
            })
            .collect();

        thread::sleep(Duration::from_millis(10));
        flag.store(true, Ordering::Relaxed);

        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(observed.load(Ordering::Relaxed), 8);
    }

    #[test]
    fn reverse_adapter_clone_chain_preserves_state() {
        use core::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        let flag = Arc::new(AtomicBool::new(false));
        let stop = CancelHandle::from_atomic(flag.clone());
        let stop_clone = stop.clone();
        let fn_stop = FnStop::new(move || stop_clone.check_cancel().is_err());
        let fn_stop_clone = fn_stop.clone();

        assert!(stop.check_cancel().is_ok());
        assert!(!fn_stop.should_stop());
        assert!(!fn_stop_clone.should_stop());

        flag.store(true, Ordering::Relaxed);

        assert!(stop.check_cancel().is_err());
        assert!(fn_stop.should_stop());
        assert!(fn_stop_clone.should_stop());

        flag.store(false, Ordering::Relaxed);
        assert!(stop.check_cancel().is_ok());
        assert!(!fn_stop.should_stop());
        assert!(!fn_stop_clone.should_stop());
    }

    #[test]
    fn none_cancel_handle_bridges_to_fnstop() {
        let my_stop = CancelHandle::none();
        let bridged = FnStop::new(move || my_stop.check_cancel().is_err());
        let data = vec![0u8; 1000];
        assert!(enough_decode(&data, &bridged).is_ok());
    }

    #[test]
    fn owned_adapter_preserves_timeout() {
        let handle = CancelHandle::new(|| Err(ZReason::TimedOut));
        assert_eq!(to_enough_stop(&handle).check(), Err(EReason::TimedOut));
    }
}

#[cfg(test)]
mod borrowed {
    use super::bridge::{FromParent, ToParent};
    use super::*;
    use core::cell::Cell;
    use enough::{Stop, StopReason, Unstoppable};

    #[test]
    fn check_can_change_between_calls_and_stop_mid_call() {
        let decoder = Decoder;
        let input = [255; 1025];
        let expected = vec![0; 1025];
        assert_eq!(decoder.decode(&input).unwrap(), expected);
        assert_eq!(decoder.decode(&[]), Err(DecodeError::Empty));
        let calls = Cell::new(0);
        {
            let check = || {
                calls.set(calls.get() + 1);
                if calls.get() == 2 {
                    Err(CancelReason::TimedOut)
                } else {
                    Ok(())
                }
            };
            assert_eq!(
                decoder.decode_with_cancel(&input, &check),
                Err(DecodeError::Stopped(CancelReason::TimedOut)),
            );
        }
        assert_eq!(calls.get(), 2);
        assert_eq!(
            decoder.decode_with_cancel(&input, &|| Ok(())).unwrap(),
            expected
        );
    }

    #[test]
    fn borrowed_bridges_preserve_both_reasons() {
        fn decode_strip(stop: &dyn Stop) -> Result<Vec<u8>, DecodeError> {
            Decoder.decode_with_cancel(&[1], &FromParent(stop))
        }

        for (local, parent) in [
            (CancelReason::Cancelled, StopReason::Cancelled),
            (CancelReason::TimedOut, StopReason::TimedOut),
        ] {
            let check = || Err(local);
            let adapter = ToParent(&check);
            assert!(adapter.may_stop());
            assert_eq!(adapter.check(), Err(parent));
            assert_eq!(decode_strip(&adapter), Err(DecodeError::Stopped(local)));
        }
    }

    #[test]
    fn no_op_hint_survives_both_bridges() {
        struct Never;
        impl Cancellation for Never {
            fn check_cancel(&self) -> Result<(), CancelReason> {
                panic!("a disabled check was polled")
            }
            fn may_cancel(&self) -> bool {
                false
            }
        }
        let parent = ToParent(&Never);
        assert!((&parent as &dyn Stop).live().is_none());
        assert!(!FromParent(&Unstoppable).may_cancel());
        assert_eq!(
            Decoder.decode_with_cancel(&[1], &FromParent(&parent)),
            Ok(vec![2])
        );
    }
}
