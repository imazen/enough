//! Optional shared ownership for callbacks that can outlive the caller.
//! Copy alongside `zerodep.rs` on targets with alloc and pointer atomics.

extern crate alloc;
use super::zerodep::{CancelReason, Cancellation};
use alloc::sync::Arc;
use core::fmt;
use core::sync::atomic::{AtomicBool, Ordering};

/// Clone to share a callback across jobs. Borrow it as `&dyn Cancellation`.
#[derive(Clone, Default)]
pub struct CancelHandle {
    inner: Option<Arc<dyn Fn() -> Result<(), CancelReason> + Send + Sync>>,
}

impl CancelHandle {
    /// A check that never fires. No allocation.
    pub const fn none() -> Self {
        Self { inner: None }
    }

    /// Allocate once. The callback must own any non-static state it uses.
    pub fn new(f: impl Fn() -> Result<(), CancelReason> + Send + Sync + 'static) -> Self {
        Self {
            inner: Some(Arc::new(f)),
        }
    }

    /// A boolean flag can report only explicit cancellation.
    pub fn from_flag(f: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self::new(move || {
            if f() {
                Err(CancelReason::Cancelled)
            } else {
                Ok(())
            }
        })
    }

    /// Check only the flag. Use a custom closure to synchronize other data.
    pub fn from_atomic(flag: Arc<AtomicBool>) -> Self {
        Self::from_flag(move || flag.load(Ordering::Relaxed))
    }

    /// Skip allocation for a source that can never fire.
    pub fn maybe(f: Option<impl Fn() -> Result<(), CancelReason> + Send + Sync + 'static>) -> Self {
        f.map_or_else(Self::none, Self::new)
    }

    /// Like [Self::maybe] for a boolean source.
    pub fn maybe_flag(f: Option<impl Fn() -> bool + Send + Sync + 'static>) -> Self {
        f.map_or_else(Self::none, Self::from_flag)
    }
}

impl Cancellation for CancelHandle {
    #[inline]
    fn check_cancel(&self) -> Result<(), CancelReason> {
        match &self.inner {
            Some(f) => f(),
            None => Ok(()),
        }
    }

    #[inline]
    fn may_cancel(&self) -> bool {
        self.inner.is_some()
    }
}

impl fmt::Debug for CancelHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CancelHandle")
            .field("may_cancel", &self.may_cancel())
            .finish()
    }
}
