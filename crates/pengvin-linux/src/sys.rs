
use std::ffi::CStr;
use std::fs::File;
use std::io;
use std::ops::Range;
#[cfg(unix)]
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd};

/// The calling thread's OS tid. Async-signal-safe.
#[cfg(unix)]
pub fn tid() -> u32 {
    // SAFETY: `gettid` takes no arguments and cannot fail.
    unsafe { libc::syscall(libc::SYS_gettid) as u32 }
}

#[cfg(windows)]
pub fn tid() -> u32 {
    // SAFETY: `GetCurrentThreadId` takes no arguments and cannot fail.
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}

#[cfg(unix)]
pub fn page_size() -> usize {
    // SAFETY: `sysconf` takes an integer name and reads nothing else.
    unsafe { libc::sysconf(libc::_SC_PAGESIZE) as usize }
}

#[cfg(windows)]
pub fn page_size() -> usize {
    use windows_sys::Win32::System::SystemInformation::{GetSystemInfo, SYSTEM_INFO};
    // SAFETY: `SYSTEM_INFO` is plain C data, initialized by `GetSystemInfo`.
    let mut info: SYSTEM_INFO = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is a valid out-pointer.
    unsafe { GetSystemInfo(&mut info) };
    info.dwPageSize as usize
}

#[cfg(unix)]
pub fn uid() -> u32 {
    // SAFETY: no arguments; cannot fail.
    unsafe { libc::getuid() }
}

#[cfg(windows)]
pub fn uid() -> u32 {
    0
}

#[cfg(unix)]
pub fn euid() -> u32 {
    // SAFETY: no arguments; cannot fail.
    unsafe { libc::geteuid() }
}

#[cfg(windows)]
pub fn euid() -> u32 {
    0
}

#[cfg(unix)]
pub fn egid() -> u32 {
    // SAFETY: no arguments; cannot fail.
    unsafe { libc::getegid() }
}

#[cfg(windows)]
pub fn egid() -> u32 {
    0
}

/// A CPU mask as the kernel's `cpu_set_t` holds it: bit `c % 64` of word `c / 64` for CPU `c`.
#[cfg(unix)]
pub type CpuMask = [u64; libc::CPU_SETSIZE as usize / 64];

#[cfg(windows)]
pub type CpuMask = [u64; 1024 / 64];

#[cfg(unix)]
pub fn affinity(tid: i32) -> io::Result<CpuMask> {
    let mut mask: CpuMask = [0; _];
    // SAFETY: the kernel writes at most `size_of_val(&mask)` bytes into our local `mask`.
    if unsafe { libc::sched_getaffinity(tid, size_of_val(&mask), mask.as_mut_ptr().cast()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(mask)
}

#[cfg(windows)]
pub fn affinity(tid: i32) -> io::Result<CpuMask> {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentThread, GetProcessAffinityMask, OpenThread,
        THREAD_QUERY_LIMITED_INFORMATION,
    };
    #[repr(C)]
    #[derive(Default)]
    struct WinGroupAffinity {
        mask: usize,
        group: u16,
        reserved: [u16; 3],
    }
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryInformationThread(
            thread_handle: *mut c_void,
            info_class: u32,
            info: *mut c_void,
            info_length: u32,
            return_length: *mut u32,
        ) -> i32;
    }

    const THREAD_GROUP_INFORMATION: u32 = 30;
    let (handle, owned) = if tid == 0 {
        // SAFETY: pseudo-handle does not need closing.
        (unsafe { GetCurrentThread() }, false)
    } else {
        let h = unsafe { OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, tid as u32) };
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        (h, true)
    };
    let mut ga = WinGroupAffinity::default();
    let status = unsafe {
        NtQueryInformationThread(
            handle,
            THREAD_GROUP_INFORMATION,
            (&raw mut ga).cast(),
            size_of::<WinGroupAffinity>() as u32,
            std::ptr::null_mut(),
        )
    };
    if owned {
        unsafe { CloseHandle(handle) };
    }
    if status >= 0 && ga.mask != 0 {
        let mut mask: CpuMask = [0; 16];
        mask[0] = ga.mask as u64;
        return Ok(mask);
    }

    let mut proc_mask: usize = 0;
    let mut sys_mask: usize = 0;
    if unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut proc_mask, &mut sys_mask) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut mask: CpuMask = [0; 16];
    mask[0] = proc_mask as u64;
    Ok(mask)
}

#[cfg(unix)]
pub fn set_affinity(tid: i32, mask: &CpuMask) -> io::Result<()> {
    // SAFETY: the kernel reads `size_of_val(mask)` bytes from the borrowed `mask`.
    if unsafe { libc::sched_setaffinity(tid, size_of_val(mask), mask.as_ptr().cast()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
pub fn set_affinity(tid: i32, mask: &CpuMask) -> io::Result<()> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, OpenThread, SetThreadAffinityMask, THREAD_QUERY_INFORMATION,
        THREAD_SET_INFORMATION,
    };
    let bits = mask[0] as usize;
    if bits == 0 {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let (handle, owned) = if tid == 0 {
        (unsafe { GetCurrentThread() }, false)
    } else {
        let h = unsafe {
            OpenThread(
                THREAD_SET_INFORMATION | THREAD_QUERY_INFORMATION,
                0,
                tid as u32,
            )
        };
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        (h, true)
    };
    let prev = unsafe { SetThreadAffinityMask(handle, bits) };
    let err = if prev == 0 {
        Some(io::Error::last_os_error())
    } else {
        None
    };
    if owned {
        unsafe { CloseHandle(handle) };
    }
    match err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

#[cfg(unix)]
pub fn priority(tid: u32) -> io::Result<i32> {
    // SAFETY: integer arguments only; errno is cleared first so a nice of -1 is told apart
    // from a failure, as getpriority(2) prescribes.
    let nice = unsafe {
        *libc::__errno_location() = 0;
        libc::getpriority(libc::PRIO_PROCESS, tid)
    };
    let error = io::Error::last_os_error();
    if nice == -1 && error.raw_os_error().is_some_and(|code| code != 0) {
        return Err(error);
    }
    Ok(nice)
}

#[cfg(windows)]
pub fn priority(_tid: u32) -> io::Result<i32> {
    Ok(0)
}

#[cfg(unix)]
pub fn set_priority(tid: u32, nice: i32) -> io::Result<()> {
    // SAFETY: integer arguments only.
    if unsafe { libc::setpriority(libc::PRIO_PROCESS, tid, nice) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
pub fn set_priority(_tid: u32, _nice: i32) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
pub fn rlimit(resource: libc::__rlimit_resource_t) -> io::Result<(u64, u64)> {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: the kernel writes one `rlimit` into our local.
    if unsafe { libc::getrlimit(resource, &mut limit) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((limit.rlim_cur, limit.rlim_max))
}

#[cfg(unix)]
pub fn timer_slack() -> io::Result<u64> {
    // SAFETY: integer arguments only.
    let slack = unsafe { libc::prctl(libc::PR_GET_TIMERSLACK, 0, 0, 0, 0) };
    if slack < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(slack as u64)
}

#[cfg(windows)]
pub fn timer_slack() -> io::Result<u64> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

#[cfg(unix)]
pub fn set_timer_slack(ns: u64) -> io::Result<()> {
    // SAFETY: integer arguments only.
    if unsafe { libc::prctl(libc::PR_SET_TIMERSLACK, ns as libc::c_ulong, 0, 0, 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
pub fn set_timer_slack(_ns: u64) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
#[expect(clippy::undocumented_unsafe_blocks)]
pub fn set_fair_slice(tid: u32, slice_ns: u64) -> io::Result<()> {
    let size = size_of::<libc::sched_attr>() as u32;
    let mut attr = libc::sched_attr {
        size,
        sched_policy: 0,
        sched_flags: 0,
        sched_nice: 0,
        sched_priority: 0,
        sched_runtime: 0,
        sched_deadline: 0,
        sched_period: 0,
    };
    if unsafe { libc::syscall(libc::SYS_sched_getattr, tid, &mut attr, size, 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if !matches!(attr.sched_policy as i32, libc::SCHED_OTHER | libc::SCHED_BATCH)
        || attr.sched_runtime == slice_ns
    {
        return Ok(());
    }
    attr.size = size;
    attr.sched_flags &= libc::SCHED_FLAG_RESET_ON_FORK as u64;
    attr.sched_runtime = slice_ns;
    if unsafe { libc::syscall(libc::SYS_sched_setattr, tid, &attr, 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
pub fn set_fair_slice(_tid: u32, _slice_ns: u64) -> io::Result<()> {
    Ok(())
}

/// Names the calling thread; the kernel keeps 15 bytes and refuses a longer name.
#[cfg(unix)]
pub fn set_thread_name(name: &CStr) -> io::Result<()> {
    // SAFETY: our own pthread, and a NUL-terminated name the kernel only reads.
    match unsafe { libc::pthread_setname_np(libc::pthread_self(), name.as_ptr()) } {
        0 => Ok(()),
        code => Err(io::Error::from_raw_os_error(code)),
    }
}

#[cfg(windows)]
pub fn set_thread_name(_name: &CStr) -> io::Result<()> {
    Ok(())
}

/// Leaves the process's user and network namespaces for new ones of its own. The kernel refuses
/// it (`EINVAL`) once the process has a second thread.
#[cfg(unix)]
pub fn unshare_user_net() -> io::Result<()> {
    // SAFETY: integer flags only; these two touch no memory, fd or filesystem state of ours.
    if unsafe { libc::unshare(libc::CLONE_NEWUSER | libc::CLONE_NEWNET) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
pub fn unshare_user_net() -> io::Result<()> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

#[cfg(unix)]
pub fn stack() -> io::Result<Range<usize>> {
    let mut address: *mut libc::c_void = std::ptr::null_mut();
    let mut size = 0usize;
    // SAFETY: the attribute is a local the first call initialises and the last destroys; the
    // stack's address and size are written into locals of ours. Nothing is dereferenced.
    let code = unsafe {
        let mut attr: libc::pthread_attr_t = std::mem::zeroed();
        match libc::pthread_getattr_np(libc::pthread_self(), &mut attr) {
            0 => {
                let code = libc::pthread_attr_getstack(&attr, &mut address, &mut size);
                libc::pthread_attr_destroy(&mut attr);
                code
            }
            code => code,
        }
    };
    if code != 0 {
        return Err(io::Error::from_raw_os_error(code));
    }
    let low = address as usize;
    Ok(low..low.saturating_add(size))
}

#[cfg(windows)]
pub fn stack() -> io::Result<Range<usize>> {
    use windows_sys::Win32::System::Threading::GetCurrentThreadStackLimits;
    let mut low: usize = 0;
    let mut high: usize = 0;
    // SAFETY: `low` and `high` are valid out-pointers.
    unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
    Ok(low..high)
}

#[cfg(unix)]
pub fn memfd(name: &CStr, flags: libc::c_uint, bytes: usize) -> io::Result<File> {
    // SAFETY: `name` is NUL-terminated and `memfd_create` reads nothing else; the fd it returns,
    // once it is one, is new and owned by nothing else.
    let fd = unsafe {
        let fd = libc::memfd_create(name.as_ptr(), flags);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        OwnedFd::from_raw_fd(fd)
    };
    let file = File::from(fd);
    file.set_len(bytes as u64)?;
    Ok(file)
}

#[cfg(windows)]
pub fn memfd(_name: &CStr, _flags: u32, _bytes: usize) -> io::Result<File> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

/// Copies our own memory at `at` into `into` through the kernel, which refuses (`EFAULT`) what
/// is not mapped readable instead of faulting. Says how many bytes it copied.
#[cfg(unix)]
pub fn read_own(at: usize, into: &mut [u8]) -> io::Result<usize> {
    let local = libc::iovec {
        iov_base: into.as_mut_ptr().cast(),
        iov_len: into.len(),
    };
    let remote = libc::iovec {
        iov_base: at as *mut libc::c_void,
        iov_len: into.len(),
    };
    // SAFETY: the kernel writes at most `into.len()` bytes into the borrowed `into`; the remote
    // side is only read, by the kernel, which checks it and fails rather than fault.
    let read = unsafe { libc::process_vm_readv(libc::getpid(), &local, 1, &remote, 1, 0) };
    if read < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(read as usize)
}

#[cfg(windows)]
pub fn read_own(at: usize, into: &mut [u8]) -> io::Result<usize> {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut read: usize = 0;
    // SAFETY: `ReadProcessMemory` safely validates `at..at + into.len()` in the kernel.
    if unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            at as *const _,
            into.as_mut_ptr().cast(),
            into.len(),
            &mut read,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(read)
}

pub fn write_profile() {
    #[cfg(profile_generate)]
    {
        unsafe extern "C" {
            fn __llvm_profile_write_file() -> libc::c_int;
        }
        unsafe { __llvm_profile_write_file() };
    }
}

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

static EXIT_FLUSH: AtomicUsize = AtomicUsize::new(0);
static ATEXIT_INSTALLED: AtomicBool = AtomicBool::new(false);

extern "C" fn atexit_flush() {
    flush_before_exit();
}

fn install_atexit() {
    if !ATEXIT_INSTALLED.swap(true, Ordering::AcqRel) {
        // SAFETY: `atexit_flush` is a plain `extern "C" fn()` with `'static` lifetime.
        unsafe { libc::atexit(atexit_flush) };
    }
}

/// Ensures [`flush_before_exit`] runs on `std::process::exit` / C `exit()`.
pub(crate) fn ensure_exit_flush() {
    install_atexit();
}

/// Registers a callback that drains buffered logs before [`exit_now`], [`abort_now`], `exec`,
/// and any `std::process::exit` / C `exit()` (via `libc::atexit`).
pub fn register_exit_flush(f: fn()) {
    EXIT_FLUSH.store(f as usize, Ordering::Release);
    install_atexit();
}

/// Stops any active hidraw rumble and runs the registered pre-exit flush callback, if any.
pub fn flush_before_exit() {
    crate::input::pad::stop_active_hid_rumble();
    let ptr = EXIT_FLUSH.load(Ordering::Acquire);
    if ptr != 0 {
        // SAFETY: `ptr` was stored from a valid `fn()` by [`register_exit_flush`].
        let f: fn() = unsafe { std::mem::transmute(ptr) };
        f();
    }
}

/// Ends the process now with `code`: flushes any registered log writer and writes profile data
/// (in `-Cprofile-generate` builds), then calls `_exit(code)` without running destructors.
pub fn exit_now(code: i32) -> ! {
    flush_before_exit();
    write_profile();
    #[cfg(unix)]
    // SAFETY: `_exit` takes an integer and does not return.
    unsafe {
        libc::_exit(code)
    }
    #[cfg(windows)]
    // SAFETY: `ExitProcess` terminates the process and does not return.
    unsafe {
        windows_sys::Win32::System::Threading::ExitProcess(code as u32)
    }
}

/// Flushes any registered log writer, then terminates the process with `abort(3)`.
pub fn abort_now() -> ! {
    flush_before_exit();
    #[cfg(unix)]
    // SAFETY: `abort` terminates the process and does not return.
    unsafe {
        libc::abort()
    }
    #[cfg(windows)]
    std::process::abort()
}

/// Returns `(total_ram_bytes, available_ram_bytes)`.
pub fn memory_status() -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        let mut total = None;
        let mut avail = None;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                total = rest.split_whitespace().next()?.parse::<u64>().ok().map(|k| k << 10);
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                avail = rest.split_whitespace().next()?.parse::<u64>().ok().map(|k| k << 10);
            }
        }
        Some((total?, avail.unwrap_or(total?)))
    }
    #[cfg(windows)]
    {
        #[repr(C)]
        struct MemoryStatusEx {
            dw_length: u32,
            dw_memory_load: u32,
            ull_total_phys: u64,
            ull_avail_phys: u64,
            ull_total_page_file: u64,
            ull_avail_page_file: u64,
            ull_total_virtual: u64,
            ull_avail_virtual: u64,
            ull_avail_ext_virtual: u64,
        }
        unsafe extern "system" {
            fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
        }
        let mut status: MemoryStatusEx = unsafe { std::mem::zeroed() };
        status.dw_length = size_of::<MemoryStatusEx>() as u32;
        if unsafe { GlobalMemoryStatusEx(&raw mut status) } != 0 {
            Some((status.ull_total_phys, status.ull_avail_phys))
        } else {
            None
        }
    }
}

/// Returns `(resident_bytes, peak_resident_bytes)` for the current process.
pub fn process_memory_bytes() -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        let text = std::fs::read_to_string("/proc/self/status").ok()?;
        let mut rss = None;
        let mut hwm = None;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                rss = rest.split_whitespace().next()?.parse::<u64>().ok().map(|k| k << 10);
            } else if let Some(rest) = line.strip_prefix("VmHWM:") {
                hwm = rest.split_whitespace().next()?.parse::<u64>().ok().map(|k| k << 10);
            }
        }
        let rss = rss?;
        Some((rss, hwm.unwrap_or(rss)))
    }
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        #[repr(C)]
        struct ProcessMemoryCounters {
            cb: u32,
            page_fault_count: u32,
            peak_working_set_size: usize,
            working_set_size: usize,
            quota_peak_paged_pool_usage: usize,
            quota_paged_pool_usage: usize,
            quota_peak_non_paged_pool_usage: usize,
            quota_non_paged_pool_usage: usize,
            pagefile_usage: usize,
            peak_pagefile_usage: usize,
        }
        unsafe extern "system" {
            fn GetModuleHandleA(lp_module_name: *const u8) -> *mut c_void;
            fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *mut c_void;
        }
        type FnK32GetProcessMemoryInfo = unsafe extern "system" fn(
            process: *mut c_void,
            ppsmem_counters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
        static FN: std::sync::OnceLock<Option<FnK32GetProcessMemoryInfo>> = std::sync::OnceLock::new();
        let get_pmi = (*FN.get_or_init(|| unsafe {
            let k32 = GetModuleHandleA(c"kernel32.dll".as_ptr().cast());
            if k32.is_null() {
                return None;
            }
            let p = GetProcAddress(k32, c"K32GetProcessMemoryInfo".as_ptr().cast());
            if p.is_null() {
                None
            } else {
                Some(std::mem::transmute::<*mut c_void, FnK32GetProcessMemoryInfo>(p))
            }
        }))?;
        let mut pmc: ProcessMemoryCounters = unsafe { std::mem::zeroed() };
        pmc.cb = size_of::<ProcessMemoryCounters>() as u32;
        if unsafe { get_pmi(GetCurrentProcess() as *mut _, &raw mut pmc, pmc.cb) } != 0 {
            Some((pmc.working_set_size as u64, pmc.peak_working_set_size as u64))
        } else {
            None
        }
    }
}

/// Fills `out` with cryptographic random bytes from the host OS.
pub fn fill_random(out: &mut [u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Read;
        std::fs::File::open("/dev/urandom")?.read_exact(out)
    }
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        unsafe extern "system" {
            fn LoadLibraryA(lp_lib_file_name: *const u8) -> *mut c_void;
            fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *mut c_void;
        }
        type FnRtlGenRandom = unsafe extern "system" fn(buffer: *mut c_void, length: u32) -> u8;
        static FN: std::sync::OnceLock<Option<FnRtlGenRandom>> = std::sync::OnceLock::new();
        let rtl_gen_random = FN
            .get_or_init(|| unsafe {
                let advapi = LoadLibraryA(c"advapi32.dll".as_ptr().cast());
                if advapi.is_null() {
                    return None;
                }
                let p = GetProcAddress(advapi, c"SystemFunction036".as_ptr().cast());
                if p.is_null() {
                    None
                } else {
                    Some(std::mem::transmute::<*mut c_void, FnRtlGenRandom>(p))
                }
            })
            .ok_or_else(|| std::io::Error::from_raw_os_error(libc::ENOSYS))?;
        for chunk in out.chunks_mut(u32::MAX as usize) {
            if unsafe { rtl_gen_random(chunk.as_mut_ptr().cast(), chunk.len() as u32) } == 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        Ok(())
    }
}

#[cfg(unix)]
fn interface_request(name: &str) -> io::Result<libc::ifreq> {
    if name.len() >= libc::IFNAMSIZ || name.bytes().any(|b| b == 0) {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    // SAFETY: `ifreq` is plain C data, valid all zero.
    let mut request: libc::ifreq = unsafe { std::mem::zeroed() };
    for (to, &from) in request.ifr_name.iter_mut().zip(name.as_bytes()) {
        *to = from as libc::c_char;
    }
    Ok(request)
}

#[cfg(unix)]
pub fn interface_flags(socket: BorrowedFd<'_>, name: &str) -> io::Result<i32> {
    let mut request = interface_request(name)?;
    // SAFETY: `SIOCGIFFLAGS` writes the flags into our local `ifreq`.
    if unsafe { libc::ioctl(socket.as_raw_fd(), libc::SIOCGIFFLAGS as _, &mut request) } < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `ifru_flags` is the member `SIOCGIFFLAGS` fills; every bit pattern is a `c_short`.
    Ok(i32::from(unsafe { request.ifr_ifru.ifru_flags }))
}

#[cfg(unix)]
pub fn set_interface_flags(socket: BorrowedFd<'_>, name: &str, flags: i32) -> io::Result<()> {
    let mut request = interface_request(name)?;
    request.ifr_ifru.ifru_flags = flags as libc::c_short;
    // SAFETY: `SIOCSIFFLAGS` reads our local `ifreq`.
    if unsafe { libc::ioctl(socket.as_raw_fd(), libc::SIOCSIFFLAGS as _, &request) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_marker() {
        #[cfg(unix)]
        // SAFETY: async-signal-safe `write(2)` to stderr for exit-hook verification.
        unsafe {
            libc::write(2, c"EXIT_FLUSH_RAN\n".as_ptr().cast(), 15);
        }
        #[cfg(windows)]
        {
            use std::io::Write;
            let _ = std::io::stderr().write_all(b"EXIT_FLUSH_RAN\n");
        }
    }

    #[test]
    fn registered_exit_flush_runs_on_process_exit_and_exit_now() {
        for mode in ["child-process-exit", "child-exit-now"] {
            if std::env::args().any(|a| a == mode) {
                register_exit_flush(write_marker);
                if mode == "child-process-exit" {
                    std::process::exit(0);
                } else {
                    exit_now(0);
                }
            }
        }
        let exe = std::env::current_exe().unwrap();
        for mode in ["child-process-exit", "child-exit-now"] {
            let out = std::process::Command::new(&exe)
                .args([
                    "--exact",
                    "sys::tests::registered_exit_flush_runs_on_process_exit_and_exit_now",
                    "--test-threads=1",
                    mode,
                ])
                .output()
                .unwrap();
            assert!(out.status.success(), "{mode}: status {:?}", out.status);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                stderr.contains("EXIT_FLUSH_RAN"),
                "{mode}: exit flush marker missing from stderr: {stderr:?}"
            );
        }
    }
}
