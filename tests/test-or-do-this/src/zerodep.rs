//! Copy this file to borrow cancellation checks without any dependencies.
//! Only `core` is needed. The error trait implementation requires Rust 1.81.

/// Why the caller wants the operation to stop.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
#[non_exhaustive]
pub enum CancelReason {
    /// The caller explicitly cancelled.
    Cancelled,
    /// The deadline expired.
    TimedOut,
}

impl core::fmt::Display for CancelReason {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Cancelled => "operation cancelled",
            Self::TimedOut => "operation timed out",
        })
    }
}

impl core::error::Error for CancelReason {}

/// Accept `&dyn Cancellation` for the duration of an operation.
/// A synchronous caller can lend a closure that borrows local state.
pub trait Cancellation {
    /// Return `Ok(())` to continue or the reason to stop.
    #[track_caller]
    fn check_cancel(&self) -> Result<(), CancelReason>;

    /// Return false only if this check can never fire. A clear flag may change.
    fn may_cancel(&self) -> bool {
        true
    }
}

impl<F: Fn() -> Result<(), CancelReason>> Cancellation for F {
    #[inline]
    fn check_cancel(&self) -> Result<(), CancelReason> {
        self()
    }
}
