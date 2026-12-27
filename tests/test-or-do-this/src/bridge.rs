//! Place these adapters in the crate that knows both APIs.
//! Both reason enums are non-exhaustive across crate boundaries.
//! Treat unknown future reasons as cancellation so the operation still stops.

use super::zerodep::{CancelReason, Cancellation};
use enough::{Stop, StopReason};

/// Lend a parent check to a zero-dependency codec.
pub struct FromParent<'a>(pub &'a dyn Stop);

impl Cancellation for FromParent<'_> {
    fn check_cancel(&self) -> Result<(), CancelReason> {
        self.0.check().map_err(|reason| match reason {
            StopReason::TimedOut => CancelReason::TimedOut,
            _ => CancelReason::Cancelled,
        })
    }

    fn may_cancel(&self) -> bool {
        self.0.may_stop()
    }
}

/// Lend a thread-safe check to a library that accepts `&dyn Stop`.
pub struct ToParent<'a>(pub &'a (dyn Cancellation + Sync));

impl Stop for ToParent<'_> {
    fn check(&self) -> Result<(), StopReason> {
        self.0.check_cancel().map_err(|reason| match reason {
            CancelReason::TimedOut => StopReason::TimedOut,
            _ => StopReason::Cancelled,
        })
    }

    fn may_stop(&self) -> bool {
        self.0.may_cancel()
    }
}
