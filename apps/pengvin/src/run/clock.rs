use std::ffi::CStr;

pub fn now() -> libc::time_t {
    #[cfg(unix)]
    unsafe { libc::time(std::ptr::null_mut()) }
    #[cfg(windows)]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as libc::time_t)
    }
}

fn format(at: libc::time_t, pattern: &CStr) -> String {
    let mut local: libc::tm = unsafe { std::mem::zeroed() };
    let mut text = [0u8; 64];
    #[cfg(unix)]
    let written = unsafe {
        libc::localtime_r(&at, &mut local);
        libc::strftime(text.as_mut_ptr().cast(), text.len(), pattern.as_ptr(), &local)
    };
    #[cfg(windows)]
    let written = unsafe {
        unsafe extern "C" {
            fn _localtime64_s(tm: *mut libc::tm, time: *const i64) -> libc::c_int;
            fn strftime(
                s: *mut libc::c_char,
                max: usize,
                format: *const libc::c_char,
                tm: *const libc::tm,
            ) -> usize;
        }
        let secs = at as i64;
        if _localtime64_s(&mut local, &secs) == 0 {
            strftime(text.as_mut_ptr().cast(), text.len(), pattern.as_ptr(), &local)
        } else {
            0
        }
    };
    String::from_utf8_lossy(&text[..written]).into_owned()
}

pub fn compact(at: libc::time_t) -> String {
    format(at, c"%Y%m%d-%H%M%S")
}

pub fn iso(at: libc::time_t) -> String {
    format(at, c"%Y-%m-%dT%H:%M:%S%z")
}

/// "Dec 14" this year, "Dec 14, 2025" before it.
pub fn date(at: libc::time_t) -> String {
    #[cfg(unix)]
    let (this_year, prior) = (c"%b %-d", c"%b %-d, %Y");
    #[cfg(windows)]
    let (this_year, prior) = (c"%b %#d", c"%b %#d, %Y");
    if format(at, c"%Y") == format(now(), c"%Y") { format(at, this_year) } else { format(at, prior) }
}

pub fn journal(at: libc::time_t) -> String {
    format(at, c"%Y-%m-%d %H:%M:%S")
}
