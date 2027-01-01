//! A time limit. When it ends, a flag is set and a blocking read of the thread
//! that installed it returns with `ErrorKind::Interrupted`.
//!
//! Only Linux with glibc on x86_64 and aarch64, and macOS, interrupt the read.
//! Elsewhere a thread sets the flag, and a program that waits for input keeps
//! waiting.

#[cfg(any(
  all(target_os = "linux", target_env = "gnu", any(target_arch = "x86_64", target_arch = "aarch64")),
  target_os = "macos"
))]
mod system;
#[cfg(any(
  all(target_os = "linux", target_env = "gnu", any(target_arch = "x86_64", target_arch = "aarch64")),
  target_os = "macos"
))]
pub use system::Alarm;

#[cfg(not(any(
  all(target_os = "linux", target_env = "gnu", any(target_arch = "x86_64", target_arch = "aarch64")),
  target_os = "macos"
)))]
mod watcher;
#[cfg(not(any(
  all(target_os = "linux", target_env = "gnu", any(target_arch = "x86_64", target_arch = "aarch64")),
  target_os = "macos"
)))]
pub use watcher::Alarm;

#[cfg(test)]
mod tests;
