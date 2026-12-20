
#[cfg(unix)]
use std::ptr;
use std::sync::atomic::AtomicU32;

use crate::clock::{self, Deadline};

#[cfg(unix)]
const FUTEX_WAIT_BITSET_PRIVATE: libc::c_int = libc::FUTEX_WAIT_BITSET | libc::FUTEX_PRIVATE_FLAG;
#[cfg(unix)]
const FUTEX_WAKE_PRIVATE: libc::c_int = libc::FUTEX_WAKE | libc::FUTEX_PRIVATE_FLAG;
#[cfg(unix)]
const FUTEX_BITSET_MATCH_ANY: u32 = u32::MAX;

#[cfg(unix)]
const SYS_FUTEX_WAITV: libc::c_long = 449;
#[cfg(unix)]
const FUTEX_32: u32 = 2;
#[cfg(unix)]
const FUTEX_WAITV_FLAGS: u32 = FUTEX_32 | libc::FUTEX_PRIVATE_FLAG as u32;

#[allow(dead_code)]
pub(crate) const MAX_WORDS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Woke {
    /// A wake came.
    Woken,
    /// The word no longer held what was expected.
    Again,
    TimedOut,
    /// A signal ended the wait.
    Interrupted,
}

#[cfg(unix)]
#[repr(C)]
#[derive(Clone, Copy)]
struct Waitv {
    val: u64,
    uaddr: u64,
    flags: u32,
    reserved: u32,
}

#[cfg(unix)]
const NO_WAITER: Waitv = Waitv {
    val: 0,
    uaddr: 0,
    flags: 0,
    reserved: 0,
};

#[cfg(unix)]
fn errno() -> libc::c_int {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

#[cfg(unix)]
fn result(rc: libc::c_long) -> Woke {
    if rc >= 0 {
        return Woke::Woken;
    }
    match errno() {
        libc::ETIMEDOUT => Woke::TimedOut,
        libc::EINTR => Woke::Interrupted,
        _ => Woke::Again,
    }
}

/// Sleeps while `word` holds `expected`, until a [`wake`] or `deadline`.
#[cfg(unix)]
pub fn wait(word: &AtomicU32, expected: u32, deadline: Deadline) -> Woke {
    let (on, at) = match deadline {
        Deadline::Never => (0, None),
        Deadline::Monotonic(at) => (0, Some(clock::timespec(at))),
        Deadline::Realtime(at) => (libc::FUTEX_CLOCK_REALTIME, Some(clock::timespec(at))),
    };
    let timeout = at.as_ref().map_or(ptr::null(), |d| d as *const libc::timespec);
    // SAFETY: `word` is a live aligned u32; `timeout` is null or a valid absolute timespec on the
    // clock `on` names.
    result(unsafe {
        libc::syscall(
            libc::SYS_futex,
            word.as_ptr(),
            FUTEX_WAIT_BITSET_PRIVATE | on,
            expected,
            timeout,
            ptr::null::<u32>(),
            FUTEX_BITSET_MATCH_ANY,
        )
    })
}

#[cfg(windows)]
pub fn wait(word: &AtomicU32, expected: u32, deadline: Deadline) -> Woke {
    use windows_sys::Win32::Foundation::{ERROR_TIMEOUT, GetLastError};
    use windows_sys::Win32::System::Threading::{INFINITE, WaitOnAddress};

    let ms = match deadline {
        Deadline::Never => INFINITE,
        Deadline::Monotonic(at) => at
            .saturating_sub(clock::monotonic())
            .as_millis()
            .min(u128::from(INFINITE - 1)) as u32,
        Deadline::Realtime(at) => at
            .saturating_sub(clock::wall())
            .as_millis()
            .min(u128::from(INFINITE - 1)) as u32,
    };
    // SAFETY: `word` is a live aligned 4-byte atomic and `expected` is a live 4-byte stack value.
    let ok = unsafe {
        WaitOnAddress(
            word.as_ptr().cast(),
            (&raw const expected).cast(),
            size_of::<u32>(),
            ms,
        )
    };
    if ok != 0 {
        return Woke::Woken;
    }
    // SAFETY: reading last Win32 error on the current thread.
    if unsafe { GetLastError() } == ERROR_TIMEOUT {
        Woke::TimedOut
    } else {
        Woke::Again
    }
}

#[cfg(unix)]
pub(crate) fn wait_any<'a>(
    count: usize,
    word: impl Fn(usize) -> (&'a AtomicU32, u32),
    deadline: Option<std::time::Duration>,
) -> Woke {
    let count = count.min(MAX_WORDS);
    let mut waiters = [NO_WAITER; MAX_WORDS];
    for (i, slot) in waiters[..count].iter_mut().enumerate() {
        let (at, seen) = word(i);
        *slot = Waitv {
            val: u64::from(seen),
            uaddr: at.as_ptr() as u64,
            flags: FUTEX_WAITV_FLAGS,
            reserved: 0,
        };
    }
    let ts = deadline.map(clock::timespec);
    let timeout = ts.as_ref().map_or(ptr::null(), |d| d as *const libc::timespec);
    // SAFETY: every `uaddr` is a live aligned u32 borrowed for the call; `timeout` is null or a
    // valid absolute timespec on `CLOCK_MONOTONIC`.
    result(unsafe {
        libc::syscall(
            SYS_FUTEX_WAITV,
            waiters.as_ptr(),
            count as u32,
            0u32,
            timeout,
            libc::CLOCK_MONOTONIC,
        )
    })
}

#[cfg(windows)]
mod multi_wait {
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Condvar, Mutex, OnceLock};
    use std::time::Duration;

    pub static WAITERS: AtomicUsize = AtomicUsize::new(0);
    static GEN: AtomicU64 = AtomicU64::new(0);

    fn pair() -> &'static (Mutex<u64>, Condvar) {
        static PAIR: OnceLock<(Mutex<u64>, Condvar)> = OnceLock::new();
        PAIR.get_or_init(|| (Mutex::new(0), Condvar::new()))
    }

    pub fn notify() {
        if WAITERS.load(Ordering::Acquire) == 0 {
            return;
        }
        let next = GEN.fetch_add(1, Ordering::AcqRel) + 1;
        let (lock, cv) = pair();
        if let Ok(mut g) = lock.lock() {
            *g = next;
        }
        cv.notify_all();
    }

    pub fn wait_step(max_wait: Duration) {
        let gen_before = GEN.load(Ordering::Acquire);
        let (lock, cv) = pair();
        if let Ok(g) = lock.lock()
            && *g == gen_before
        {
            let _ = cv.wait_timeout(g, max_wait);
        }
    }

    pub struct Guard;

    impl Guard {
        pub fn enter() -> Self {
            WAITERS.fetch_add(1, Ordering::AcqRel);
            Self
        }
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            WAITERS.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

#[cfg(windows)]
pub(crate) fn wait_any<'a>(
    count: usize,
    word: impl Fn(usize) -> (&'a AtomicU32, u32),
    deadline: Option<std::time::Duration>,
) -> Woke {
    use std::sync::atomic::Ordering;
    let count = count.min(MAX_WORDS);
    if count == 0 {
        return Woke::TimedOut;
    }
    if count == 1 {
        let (at, seen) = word(0);
        return wait(at, seen, deadline.map_or(Deadline::Never, Deadline::Monotonic));
    }
    let _guard = multi_wait::Guard::enter();
    loop {
        for i in 0..count {
            let (at, seen) = word(i);
            if at.load(Ordering::Acquire) != seen {
                return Woke::Again;
            }
        }
        let remaining = match deadline {
            Some(at) => {
                let now = clock::monotonic();
                if now >= at {
                    return Woke::TimedOut;
                }
                at.saturating_sub(now)
            }
            None => std::time::Duration::from_millis(50),
        };
        multi_wait::wait_step(remaining.min(std::time::Duration::from_millis(5)));
    }
}

/// Wakes at most `n` waiters on `word`; how many it woke.
#[cfg(unix)]
pub fn wake(word: &AtomicU32, n: u32) -> u32 {
    // SAFETY: `word` is a live aligned u32.
    let woke = unsafe {
        libc::syscall(
            libc::SYS_futex,
            word.as_ptr(),
            FUTEX_WAKE_PRIVATE,
            n.min(i32::MAX as u32) as i32,
            ptr::null::<libc::timespec>(),
            ptr::null::<u32>(),
            0u32,
        )
    };
    u32::try_from(woke).unwrap_or(0)
}

#[cfg(windows)]
pub fn wake(word: &AtomicU32, n: u32) -> u32 {
    use windows_sys::Win32::System::Threading::{WakeByAddressAll, WakeByAddressSingle};
    if n == 0 {
        return 0;
    }
    let woke = if n == 1 {
        // SAFETY: `word` is a live u32 address.
        unsafe { WakeByAddressSingle(word.as_ptr().cast()) };
        1
    } else {
        // SAFETY: `word` is a live u32 address.
        unsafe { WakeByAddressAll(word.as_ptr().cast()) };
        n
    };
    multi_wait::notify();
    woke
}

/// Whether this kernel has `futex_waitv` (Linux 5.16), asked with no words: a kernel that has it
/// refuses that as invalid, one that does not as unknown.
#[cfg(unix)]
pub(crate) fn has_waitv() -> bool {
    // SAFETY: no words and no timeout: nothing is read or written.
    let rc = unsafe {
        libc::syscall(
            SYS_FUTEX_WAITV,
            ptr::null::<Waitv>(),
            0u32,
            0u32,
            ptr::null::<libc::timespec>(),
            libc::CLOCK_MONOTONIC,
        )
    };
    !(rc < 0 && errno() == libc::ENOSYS)
}

#[cfg(windows)]
pub(crate) fn has_waitv() -> bool {
    true
}
