
use std::time::Duration;

#[cfg(unix)]
fn read(clock: libc::clockid_t) -> Duration {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` is a valid out-pointer; every clock here exists on Linux.
    unsafe { libc::clock_gettime(clock, &mut ts) };
    Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
}

#[cfg(unix)]
pub fn monotonic() -> Duration {
    read(libc::CLOCK_MONOTONIC)
}

#[cfg(windows)]
pub fn monotonic() -> Duration {
    use windows_sys::Win32::System::Performance::{
        QueryPerformanceCounter, QueryPerformanceFrequency,
    };
    let mut freq = 0i64;
    let mut count = 0i64;
    // SAFETY: `freq` and `count` are valid out-pointers; QPC/QPF always succeed on XP+.
    unsafe {
        QueryPerformanceFrequency(&mut freq);
        QueryPerformanceCounter(&mut count);
    }
    if freq <= 0 || count <= 0 {
        return Duration::ZERO;
    }
    let nanos = (count as u128).saturating_mul(1_000_000_000) / (freq as u128);
    Duration::from_nanos(nanos as u64)
}

#[cfg(unix)]
pub fn monotonic_raw() -> Duration {
    read(libc::CLOCK_MONOTONIC_RAW)
}

#[cfg(windows)]
pub fn monotonic_raw() -> Duration {
    monotonic()
}

#[cfg(unix)]
pub fn wall() -> Duration {
    read(libc::CLOCK_REALTIME)
}

#[cfg(windows)]
pub fn wall() -> Duration {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
}

#[cfg(unix)]
pub(crate) fn timespec(at: Duration) -> libc::timespec {
    libc::timespec {
        tv_sec: at.as_secs() as libc::time_t,
        tv_nsec: at.subsec_nanos() as libc::c_long,
    }
}

/// When a wait or sleep ends: never, or at an absolute time on [`monotonic`] or [`wall`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deadline {
    Never,
    Monotonic(Duration),
    Realtime(Duration),
}

/// Sleeps until `deadline`, through signals; [`Deadline::Never`] never returns.
#[cfg(unix)]
pub fn sleep_until(deadline: Deadline) {
    let (clock, at) = match deadline {
        Deadline::Never => loop {
            sleep(Duration::from_secs(3_600));
        },
        Deadline::Monotonic(at) => (libc::CLOCK_MONOTONIC, at),
        Deadline::Realtime(at) => (libc::CLOCK_REALTIME, at),
    };
    let ts = timespec(at);
    loop {
        // SAFETY: `ts` is a valid absolute time on `clock`.
        let rc = unsafe { libc::clock_nanosleep(clock, libc::TIMER_ABSTIME, &ts, std::ptr::null_mut()) };
        if rc != libc::EINTR {
            return;
        }
    }
}

#[cfg(windows)]
pub fn sleep_until(deadline: Deadline) {
    match deadline {
        Deadline::Never => loop {
            std::thread::sleep(Duration::from_secs(3_600));
        },
        Deadline::Monotonic(at) => {
            while let Some(rem) = at.checked_sub(monotonic()) {
                if rem.is_zero() {
                    break;
                }
                std::thread::sleep(rem);
            }
        }
        Deadline::Realtime(at) => {
            while let Some(rem) = at.checked_sub(wall()) {
                if rem.is_zero() {
                    break;
                }
                std::thread::sleep(rem);
            }
        }
    }
}

pub fn sleep(span: Duration) {
    sleep_until(Deadline::Monotonic(monotonic().saturating_add(span)));
}
