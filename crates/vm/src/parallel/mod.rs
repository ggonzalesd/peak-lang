//! Parallel tasks. Each one is a machine with its own memory and event loop,
//! and a few threads run all of them. They only share shared cells and what
//! never changes.

pub(crate) mod cell;
pub(crate) mod clock;
pub(crate) mod launch;
pub(crate) mod mail;
pub(crate) mod parcel;
pub(crate) mod regions;
pub(crate) mod runtime;
pub(crate) mod share;

use std::sync::{Mutex, MutexGuard, PoisonError};

/// A thread that fails leaves the program without a result, so what it had
/// locked does not matter.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
