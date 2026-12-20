#![warn(clippy::undocumented_unsafe_blocks)]

#[cfg(windows)]
mod win_stubs;

pub mod clock;
pub mod cpu;
#[cfg(unix)]
pub mod crash;
#[cfg(windows)]
pub use win_stubs::crash;
#[cfg(unix)]
pub mod drm;
#[cfg(windows)]
pub use win_stubs::drm;
#[cfg(unix)]
pub mod fault;
#[cfg(windows)]
pub use win_stubs::fault;
pub mod futex;
pub mod input;
pub mod mem;
#[cfg(unix)]
pub mod net;
#[cfg(windows)]
pub use win_stubs::net;
#[cfg(unix)]
pub mod programs;
#[cfg(windows)]
pub use win_stubs::programs;
pub mod sys;
pub mod thread;
pub mod title;
pub mod wait;
#[cfg(unix)]
pub mod watchpoint;
#[cfg(windows)]
pub use win_stubs::watchpoint;
pub mod work_pool;
