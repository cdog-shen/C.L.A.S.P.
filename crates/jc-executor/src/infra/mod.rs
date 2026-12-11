#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub use unix::{ExecutorStream, connect};
#[cfg(windows)]
pub use windows::{ExecutorStream, connect};
