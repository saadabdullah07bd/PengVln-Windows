//! Windows implementations and platform stubs for Linux-specific modules in `pengvin-linux`.

pub mod crash {
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    pub fn register_log_pending(_flag: &'static AtomicBool, _queued_bytes: &'static AtomicUsize) {}

    pub fn install(_log_path: Option<&Path>) -> Result<(), String> {
        Ok(())
    }

    pub fn instruction_bytes_in_page(_at: usize) -> Vec<u8> {
        Vec::new()
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct MapRegion<'a> {
        pub start: usize,
        pub end: usize,
        pub perms: &'a str,
        pub offset: usize,
        pub path: &'a str,
    }

    pub fn parse_maps_line(_line: &str) -> Option<MapRegion<'_>> {
        None
    }

    pub fn describe_address_in_maps(address: usize, _maps: &str) -> String {
        format!("{address:#x}")
    }

    pub fn describe_address(address: usize) -> String {
        format!("{address:#x}")
    }

    pub fn leave_shared_memory_out_of_cores() -> Result<(), String> {
        Ok(())
    }
}

pub mod drm {
    use std::collections::HashMap;

    #[repr(C)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct AmdgpuDeviceInfo {
        pub device_id: u32,
        pub chip_rev: u32,
        pub external_rev: u32,
        pub pci_rev: u32,
        pub family: u32,
    }

    pub fn amdgpu_device_info_at_pci(_pci_slot: &str) -> Option<AmdgpuDeviceInfo> {
        None
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ConnectorInfo {
        pub name: String,
        pub vrr_capable: Option<bool>,
        pub refresh_hz: Option<u32>,
    }

    pub fn parse_edid_monitor_name(_edid: &[u8]) -> Option<String> {
        None
    }

    fn wide_to_string(buf: &[u16]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len]).trim().to_owned()
    }

    pub fn connector_display_names() -> HashMap<String, String> {
        const QDC_ONLY_ACTIVE_PATHS: u32 = 2;
        const GET_SOURCE_NAME: u32 = 1;
        const GET_TARGET_NAME: u32 = 2;
        const DISPLAY_DEVICE_ACTIVE: u32 = 1;

        #[repr(C)]
        #[derive(Clone, Copy, Default)]
        struct Luid {
            low: u32,
            high: i32,
        }
        #[repr(C)]
        #[derive(Clone, Copy, Default)]
        struct Rational {
            num: u32,
            den: u32,
        }
        #[repr(C)]
        #[derive(Clone, Copy, Default)]
        struct PathSourceInfo {
            adapter_id: Luid,
            id: u32,
            mode_info_idx: u32,
            status_flags: u32,
        }
        #[repr(C)]
        #[derive(Clone, Copy, Default)]
        struct PathTargetInfo {
            adapter_id: Luid,
            id: u32,
            mode_info_idx: u32,
            output_technology: u32,
            rotation: u32,
            scaling: u32,
            refresh_rate: Rational,
            scan_line_ordering: u32,
            target_available: i32,
            status_flags: u32,
        }
        #[repr(C)]
        #[derive(Clone, Copy, Default)]
        struct PathInfo {
            source_info: PathSourceInfo,
            target_info: PathTargetInfo,
            flags: u32,
        }
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct ModeInfo {
            _raw: [u8; 64],
        }
        impl Default for ModeInfo {
            fn default() -> Self {
                Self { _raw: [0; 64] }
            }
        }
        #[repr(C)]
        #[derive(Clone, Copy, Default)]
        struct Header {
            kind: u32,
            size: u32,
            adapter_id: Luid,
            id: u32,
        }
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct SourceDeviceName {
            header: Header,
            view_gdi_device_name: [u16; 32],
        }
        impl Default for SourceDeviceName {
            fn default() -> Self {
                Self {
                    header: Header::default(),
                    view_gdi_device_name: [0; 32],
                }
            }
        }
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct TargetDeviceName {
            header: Header,
            flags: u32,
            output_technology: u32,
            edid_manufacture_id: u16,
            edid_product_code_id: u16,
            connector_instance: u32,
            monitor_friendly_device_name: [u16; 64],
            monitor_device_path: [u16; 128],
        }
        impl Default for TargetDeviceName {
            fn default() -> Self {
                Self {
                    header: Header::default(),
                    flags: 0,
                    output_technology: 0,
                    edid_manufacture_id: 0,
                    edid_product_code_id: 0,
                    connector_instance: 0,
                    monitor_friendly_device_name: [0; 64],
                    monitor_device_path: [0; 128],
                }
            }
        }
        #[repr(C)]
        struct DisplayDeviceW {
            cb: u32,
            device_name: [u16; 32],
            device_string: [u16; 128],
            state_flags: u32,
            device_id: [u16; 128],
            device_key: [u16; 128],
        }

        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetDisplayConfigBufferSizes(
                flags: u32,
                num_path_array_elements: *mut u32,
                num_mode_info_array_elements: *mut u32,
            ) -> i32;
            fn QueryDisplayConfig(
                flags: u32,
                num_path_array_elements: *mut u32,
                path_array: *mut PathInfo,
                num_mode_info_array_elements: *mut u32,
                mode_info_array: *mut ModeInfo,
                current_topology_id: *mut u32,
            ) -> i32;
            fn DisplayConfigGetDeviceInfo(request_packet: *mut u8) -> i32;
            fn EnumDisplayDevicesW(
                device: *const u16,
                dev_num: u32,
                display_device: *mut DisplayDeviceW,
                flags: u32,
            ) -> i32;
        }

        let mut map = HashMap::new();

        // 1. Try QueryDisplayConfig for exact monitor model names (e.g. "LG ULTRAGEAR", "DELL U2723QE").
        let mut path_count = 0u32;
        let mut mode_count = 0u32;
        // SAFETY: out pointers refer to stack locals.
        if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count) } == 0
            && path_count > 0
        {
            let mut paths = vec![PathInfo::default(); path_count as usize];
            let mut modes = vec![ModeInfo::default(); mode_count.max(1) as usize];
            // SAFETY: buffers match sizes returned by GetDisplayConfigBufferSizes.
            if unsafe {
                QueryDisplayConfig(
                    QDC_ONLY_ACTIVE_PATHS,
                    &mut path_count,
                    paths.as_mut_ptr(),
                    &mut mode_count,
                    modes.as_mut_ptr(),
                    std::ptr::null_mut(),
                )
            } == 0
            {
                for path in &paths[..path_count as usize] {
                    let mut src = SourceDeviceName::default();
                    src.header = Header {
                        kind: GET_SOURCE_NAME,
                        size: std::mem::size_of::<SourceDeviceName>() as u32,
                        adapter_id: path.source_info.adapter_id,
                        id: path.source_info.id,
                    };
                    let mut dst = TargetDeviceName::default();
                    dst.header = Header {
                        kind: GET_TARGET_NAME,
                        size: std::mem::size_of::<TargetDeviceName>() as u32,
                        adapter_id: path.target_info.adapter_id,
                        id: path.target_info.id,
                    };
                    // SAFETY: headers carry exact struct sizes and types.
                    let ok_src = unsafe { DisplayConfigGetDeviceInfo((&raw mut src).cast()) } == 0;
                    // SAFETY: headers carry exact struct sizes and types.
                    let ok_dst = unsafe { DisplayConfigGetDeviceInfo((&raw mut dst).cast()) } == 0;
                    if ok_src && ok_dst {
                        let gdi = wide_to_string(&src.view_gdi_device_name);
                        let friendly = wide_to_string(&dst.monitor_friendly_device_name);
                        if !gdi.is_empty() && !friendly.is_empty() {
                            if let Some(short) = gdi.strip_prefix(r"\\.\") {
                                map.entry(short.to_owned()).or_insert_with(|| friendly.clone());
                            }
                            map.entry(gdi).or_insert(friendly);
                        }
                    }
                }
            }
        }

        // 2. Fall back to EnumDisplayDevicesW for any display (e.g. built-in laptop panels or headless displays)
        // whose QueryDisplayConfig target friendly name was empty.
        let mut dev_num = 0u32;
        loop {
            // SAFETY: POD Win32 struct zero-initialized before setting `cb`.
            let mut adapter: DisplayDeviceW = unsafe { std::mem::zeroed() };
            adapter.cb = std::mem::size_of::<DisplayDeviceW>() as u32;
            // SAFETY: adapter.cb is initialized to struct size.
            if unsafe { EnumDisplayDevicesW(std::ptr::null(), dev_num, &mut adapter, 0) } == 0 {
                break;
            }
            dev_num += 1;
            if adapter.state_flags & DISPLAY_DEVICE_ACTIVE == 0 {
                continue;
            }
            let gdi = wide_to_string(&adapter.device_name);
            if gdi.is_empty() || map.contains_key(&gdi) {
                continue;
            }
            // SAFETY: POD Win32 struct zero-initialized before setting `cb`.
            let mut mon: DisplayDeviceW = unsafe { std::mem::zeroed() };
            mon.cb = std::mem::size_of::<DisplayDeviceW>() as u32;
            let mut label = String::new();
            // SAFETY: adapter.device_name is null-terminated and mon.cb is initialized.
            if unsafe { EnumDisplayDevicesW(adapter.device_name.as_ptr(), 0, &mut mon, 0) } != 0 {
                label = wide_to_string(&mon.device_string);
            }
            if label.is_empty() {
                label = wide_to_string(&adapter.device_string);
            }
            if !label.is_empty() {
                let short = gdi.strip_prefix(r"\\.\").unwrap_or(&gdi).to_owned();
                let pretty = format!("{label} ({short})");
                map.entry(short).or_insert_with(|| pretty.clone());
                map.entry(gdi).or_insert(pretty);
            }
        }

        map
    }

    pub fn connected_connectors() -> Vec<ConnectorInfo> {
        connector_display_names()
            .into_iter()
            .filter(|(k, _)| k.starts_with(r"\\.\"))
            .map(|(name, _)| ConnectorInfo {
                name,
                vrr_capable: None,
                refresh_hz: None,
            })
            .collect()
    }
}

pub mod fault {
    use std::cell::Cell;
    use std::ffi::c_int;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicI32, AtomicPtr, AtomicUsize, Ordering};

    pub use windows_sys::Win32::System::Diagnostics::Debug::{CONTEXT, EXCEPTION_RECORD};

    #[repr(C)]
    #[allow(non_snake_case)]
    struct ExceptionPointers {
        ExceptionRecord: *mut EXCEPTION_RECORD,
        ContextRecord: *mut CONTEXT,
    }

    unsafe extern "system" {
        fn AddVectoredExceptionHandler(
            first: u32,
            handler: Option<unsafe extern "system" fn(*mut ExceptionPointers) -> i32>,
        ) -> *mut std::ffi::c_void;
    }

    pub const SIGSEGV: c_int = 11;
    pub const SIGBUS: c_int = 7;
    pub const SIGILL: c_int = 4;
    pub const SIGFPE: c_int = 8;
    pub const SIGTRAP: c_int = 5;
    pub const SIGNALS: [c_int; 5] = [SIGSEGV, SIGBUS, SIGILL, SIGFPE, SIGTRAP];
    pub const ALTERNATE_STACK: usize = 64 * 1024;

    const PLACES: usize = 7;
    const REGIONS: usize = 16;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[repr(usize)]
    pub enum Order {
        Guarded = 0,
        Dirty = 1,
        Instructions = 2,
        Watches = 3,
        ModGuard = 4,
        Title = 5,
        Crash = 6,
    }

    pub type Consumer = unsafe fn(sig: c_int, info: &EXCEPTION_RECORD, uc: &mut CONTEXT) -> bool;

    static CONSUMERS: [AtomicPtr<()>; PLACES] = [const { AtomicPtr::new(std::ptr::null_mut()) }; PLACES];
    static ASKED: [AtomicI32; PLACES] = [const { AtomicI32::new(0) }; PLACES];
    static REGION_TABLE: [[AtomicUsize; 3]; REGIONS] =
        [const { [const { AtomicUsize::new(0) }; 3] }; REGIONS];
    static GUARD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    static INSTALLED: OnceLock<Result<(), String>> = OnceLock::new();

    thread_local! {
        static OWN: Cell<[usize; 3]> = const { Cell::new([0; 3]) };
        static TOOK: Cell<[usize; 3]> = const { Cell::new([0; 3]) };
        static TRAPS: Cell<u64> = const { Cell::new(0) };
        static COLLECTING: Cell<c_int> = const { Cell::new(0) };
    }

    fn signal_bit(sig: c_int) -> i32 {
        match sig {
            SIGSEGV => 1 << 0,
            SIGBUS => 1 << 1,
            SIGILL => 1 << 2,
            SIGFPE => 1 << 3,
            SIGTRAP => 1 << 4,
            _ => 0,
        }
    }

    fn bits(signals: &[c_int]) -> i32 {
        signals.iter().fold(0, |mask, &s| mask | signal_bit(s))
    }

    fn exception_to_signal(code: u32) -> Option<c_int> {
        match code {
            0xC000_0005 | 0xC000_0006 => Some(SIGSEGV), // ACCESS_VIOLATION | IN_PAGE_ERROR
            0x8000_0002 => Some(SIGBUS),                // DATATYPE_MISALIGNMENT
            0xC000_001D | 0xC000_0096 => Some(SIGILL),  // ILLEGAL_INSTRUCTION | PRIV_INSTRUCTION
            0xC000_0094 | 0xC000_0095 | 0xC000_008D..=0xC000_0093 | 0xC000_02B4 | 0xC000_02B5 => {
                Some(SIGFPE)
            }
            0x8000_0003 | 0x8000_0004 => Some(SIGTRAP), // BREAKPOINT | SINGLE_STEP
            _ => None,
        }
    }

    unsafe fn guarded_hit(sig: c_int, _info: &EXCEPTION_RECORD, uc: &mut CONTEXT) -> bool {
        let rip = uc.Rip as usize;
        let own = OWN.with(Cell::get);
        if own[0] != 0 && rip >= own[0] && rip < own[1] {
            TOOK.with(|t| t.set(own));
            TRAPS.with(|n| n.set(n.get().saturating_add(1)));
            uc.Rip = own[2] as u64;
            uc.Rax = sig as u64;
            return true;
        }
        for slot in &REGION_TABLE {
            let start = slot[0].load(Ordering::Acquire);
            if start == 0 {
                continue;
            }
            let end = slot[1].load(Ordering::Acquire);
            let exit = slot[2].load(Ordering::Acquire);
            if rip >= start && rip < end {
                TOOK.with(|t| t.set([start, end, exit]));
                TRAPS.with(|n| n.set(n.get().saturating_add(1)));
                uc.Rip = exit as u64;
                uc.Rax = sig as u64;
                return true;
            }
        }
        false
    }

    unsafe extern "system" fn veh_dispatch(ptrs: *mut ExceptionPointers) -> i32 {
        const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
        const EXCEPTION_CONTINUE_EXECUTION: i32 = -1;
        if ptrs.is_null() {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        // SAFETY: Windows VEH passes valid `EXCEPTION_POINTERS` with non-null record & context.
        let (record, ctx) = unsafe {
            let p = &*ptrs;
            if p.ExceptionRecord.is_null() || p.ContextRecord.is_null() {
                return EXCEPTION_CONTINUE_SEARCH;
            }
            (&*p.ExceptionRecord, &mut *p.ContextRecord)
        };
        let Some(sig) = exception_to_signal(record.ExceptionCode as u32) else {
            return EXCEPTION_CONTINUE_SEARCH;
        };
        COLLECTING.with(|c| c.set(sig));
        if unsafe { guarded_hit(sig, record, ctx) } {
            return EXCEPTION_CONTINUE_EXECUTION;
        }
        let bit = signal_bit(sig);
        for place in 0..PLACES {
            let ptr = CONSUMERS[place].load(Ordering::Acquire);
            if ptr.is_null() || (ASKED[place].load(Ordering::Acquire) & bit) == 0 {
                continue;
            }
            // SAFETY: `register` stores only valid `Consumer` function pointers.
            let consumer: Consumer = unsafe { std::mem::transmute(ptr) };
            if unsafe { consumer(sig, record, ctx) } {
                return EXCEPTION_CONTINUE_EXECUTION;
            }
        }
        EXCEPTION_CONTINUE_SEARCH
    }

    pub fn collect_signal() -> c_int {
        COLLECTING.with(Cell::get)
    }

    pub fn register(place: Order, signals: &[c_int], consumer: Consumer) -> Result<(), String> {
        install()?;
        let slot = place as usize;
        ASKED[slot].store(bits(signals), Ordering::Release);
        CONSUMERS[slot].store(consumer as *mut (), Ordering::Release);
        Ok(())
    }

    pub fn install() -> Result<(), String> {
        INSTALLED
            .get_or_init(|| {
                // SAFETY: `veh_dispatch` matches `PVECTORED_EXCEPTION_HANDLER` and lives for `'static`.
                let handle = unsafe { AddVectoredExceptionHandler(1, Some(veh_dispatch)) };
                if handle.is_null() {
                    Err("AddVectoredExceptionHandler failed".into())
                } else {
                    Ok(())
                }
            })
            .clone()
    }

    pub fn alternate_stack() -> Result<(), String> {
        Ok(())
    }

    pub fn guard_thread(region: [usize; 3]) -> Result<[usize; 3], String> {
        install()?;
        Ok(OWN.replace(region))
    }

    pub fn took() -> [usize; 3] {
        TOOK.replace([0; 3])
    }

    pub fn traps() -> u64 {
        TRAPS.replace(0)
    }

    pub fn guard(start: usize, end: usize, exit: usize) -> Result<(), String> {
        install()?;
        let _held = GUARD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        for slot in &REGION_TABLE {
            let s = slot[0].load(Ordering::Acquire);
            if s == start {
                let e = slot[1].load(Ordering::Acquire);
                let x = slot[2].load(Ordering::Acquire);
                return if e == end && x == exit {
                    Ok(())
                } else {
                    Err(format!(
                        "guarded region {start:#x} is held with another end or exit"
                    ))
                };
            }
        }
        let Some(slot) = REGION_TABLE
            .iter()
            .find(|slot| slot[0].load(Ordering::Acquire) == 0)
        else {
            return Err("guarded region table is full".into());
        };
        slot[2].store(exit, Ordering::Release);
        slot[1].store(end, Ordering::Release);
        slot[0].store(start, Ordering::Release);
        Ok(())
    }

    pub fn read(at: usize, out: &mut [u8]) -> bool {
        if out.is_empty() {
            return true;
        }
        crate::sys::read_own(at, out).is_ok_and(|n| n == out.len())
    }

    pub(crate) fn read_slots32(at: usize, _offsets: &[u32], out: &mut [u8]) -> bool {
        read(at, out)
    }

    /// # Safety
    /// Same safety contract as Linux `fault::zero_lines`.
    pub unsafe fn zero_lines(at: usize, lines: usize) -> usize {
        if lines == 0 || at & 63 != 0 {
            return 0;
        }
        let zeros = [0u8; 64];
        let mut done = 0;
        for i in 0..lines {
            let Some(addr) = at.checked_add(i * 64) else {
                break;
            };
            // SAFETY: caller guarantees `at..at + lines * 64` holds no Rust object.
            if !unsafe { write(addr, &zeros) } {
                break;
            }
            done += 1;
        }
        done
    }

    /// # Safety
    /// Same safety contract as Linux `fault::write`.
    pub(crate) unsafe fn write(at: usize, bytes: &[u8]) -> bool {
        use windows_sys::Win32::System::Diagnostics::Debug::WriteProcessMemory;
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        if bytes.is_empty() {
            return true;
        }
        let mut wrote: usize = 0;
        // SAFETY: `WriteProcessMemory` checks `at..at + bytes.len()` in the kernel.
        unsafe {
            WriteProcessMemory(
                GetCurrentProcess(),
                at as *const _,
                bytes.as_ptr().cast(),
                bytes.len(),
                &mut wrote,
            ) != 0
                && wrote == bytes.len()
        }
    }
}

pub mod net {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Interface {
        pub name: String,
        pub flags: u32,
    }

    impl Interface {
        pub fn is_loopback(&self) -> bool {
            false
        }

        pub fn is_up(&self) -> bool {
            false
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum NetworkIsolation {
        AlreadyIsolated,
        EnteredNamespace,
    }

    pub fn interfaces() -> Result<Vec<Interface>, String> {
        Ok(Vec::new())
    }

    pub fn is_loopback_only() -> Result<bool, String> {
        Ok(false)
    }

    pub fn loopback_is_up() -> Result<bool, String> {
        Ok(true)
    }

    pub fn bring_loopback_up() -> Result<(), String> {
        Ok(())
    }

    pub fn isolate_loopback_only() -> Result<NetworkIsolation, String> {
        Ok(NetworkIsolation::EnteredNamespace)
    }
}

pub mod programs {
    use std::ffi::OsStr;
    use std::fs::File;
    use std::io;
    use std::path::Path;

    pub const HELPER: &str = "programs-helper";
    pub const OFFLINE: &str = "offline";
    pub const MOST_EXTRA: usize = 8;
    pub const MOST_ARGUMENTS: usize = 64 << 10;

    pub struct Started {
        pub pid: u32,
        pub output: File,
        pub errors: File,
        pub extra: Vec<File>,
    }

    pub struct Helper;

    impl Helper {
        pub fn start(_exe: &Path, _args: &[&str]) -> io::Result<Helper> {
            Err(io::Error::from(io::ErrorKind::Unsupported))
        }

        pub fn run(
            &self,
            _argv: &[&OsStr],
            _input: Option<()>,
            _extra: usize,
            _network: bool,
        ) -> io::Result<Started> {
            Err(io::Error::from(io::ErrorKind::Unsupported))
        }
    }

    pub fn serve(_offline: bool) -> ! {
        std::process::exit(1);
    }
}

pub mod watchpoint {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[repr(u32)]
    pub enum Kind {
        Read = 1,
        Write = 2,
        ReadWrite = 3,
        Execute = 4,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[repr(u64)]
    pub enum Width {
        One = 1,
        Two = 2,
        Four = 4,
        Eight = 8,
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Regs {
        pub rax: u64,
        pub rcx: u64,
        pub rdx: u64,
        pub rbx: u64,
        pub rsp: u64,
        pub rbp: u64,
        pub rsi: u64,
        pub rdi: u64,
        pub r8: u64,
        pub r9: u64,
        pub r10: u64,
        pub r11: u64,
        pub r12: u64,
        pub r13: u64,
        pub r14: u64,
        pub r15: u64,
        pub rip: u64,
        pub rflags: u64,
    }

    #[derive(Clone, Copy, Debug)]
    pub struct Hit {
        pub address: u64,
        pub kind: Kind,
        pub width: Width,
        pub tid: i32,
        pub regs: Regs,
        pub prev_bytes: [u8; 16],
        pub prev_len: u8,
        pub watched_value: Option<u64>,
    }

    pub type OnHit = fn(&Hit);

    pub struct WatchGuard;

    impl WatchGuard {
        pub fn armed_threads(&self) -> usize {
            0
        }

        pub fn failed_threads(&self) -> usize {
            0
        }
    }

    pub fn watch_process(
        _address: u64,
        _kind: Kind,
        _width: Width,
        _on_hit: OnHit,
    ) -> Result<WatchGuard, String> {
        Err("hardware watchpoints are not implemented on Windows yet".to_owned())
    }
}

pub mod thread_collect {
    use std::time::Duration;

    pub const CAP: usize = 512 * 1024;
    pub const WAIT: Duration = Duration::from_millis(100);
    pub const RSP: usize = 4;
    pub const RBP: usize = 5;

    #[derive(Clone, Copy, Debug, Default)]
    pub struct Registers {
        pub gpr: [u64; 16],
        pub rip: u64,
    }

    impl Registers {
        pub fn rsp(&self) -> u64 {
            self.gpr[RSP]
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum State {
        Running,
        Sleeping,
        Unknown,
    }

    #[derive(Clone, Debug)]
    pub struct Thread {
        pub tid: u32,
        pub name: String,
        pub state: State,
    }

    #[derive(Clone, Debug)]
    pub enum Syscall {
        Unknown,
    }

    pub fn install() -> Result<(), String> {
        Ok(())
    }

    pub fn parse_syscall(_text: &str) -> Option<Syscall> {
        None
    }

    pub fn syscall_name(_nr: u64) -> Option<&'static str> {
        None
    }

    pub fn describe(_syscall: &Syscall, _place: impl Fn(u64) -> String) -> String {
        String::new()
    }

    pub fn cpu_list(cpus: &[usize]) -> String {
        cpus.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn collect() -> Result<Vec<Thread>, String> {
        Ok(Vec::new())
    }

    pub fn dump(_tag: Option<&str>) {}

    pub fn report(_tag: Option<&str>) -> String {
        String::new()
    }
}

pub mod input_win {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    use crate::input::{
        A, B, ControllerState, DOWN, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, RIGHT, RIGHT_SHOULDER,
        RIGHT_STICK, UP, VIEW, X, Y,
    };

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    #[allow(non_snake_case)]
    struct XInputGamepad {
        wButtons: u16,
        bLeftTrigger: u8,
        bRightTrigger: u8,
        sThumbLX: i16,
        sThumbLY: i16,
        sThumbRX: i16,
        sThumbRY: i16,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    #[allow(non_snake_case)]
    struct XInputState {
        dwPacketNumber: u32,
        Gamepad: XInputGamepad,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    #[allow(non_snake_case)]
    struct XInputVibration {
        wLeftMotorSpeed: u16,
        wRightMotorSpeed: u16,
    }

    type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;
    type XInputSetStateFn = unsafe extern "system" fn(u32, *const XInputVibration) -> u32;

    struct XInputApi {
        get_state: XInputGetStateFn,
        set_state: Option<XInputSetStateFn>,
    }

    // SAFETY: function pointers from process-global `xinput1_4.dll` / `xinput9_1_0.dll`.
    unsafe impl Send for XInputApi {}
    unsafe impl Sync for XInputApi {}

    fn xinput_api() -> Option<&'static XInputApi> {
        static API: OnceLock<Option<XInputApi>> = OnceLock::new();
        API.get_or_init(|| {
            unsafe extern "system" {
                fn LoadLibraryA(name: *const u8) -> *mut c_void;
                fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
            }
            for dll in [c"xinput1_4.dll", c"xinput1_3.dll", c"xinput9_1_0.dll"] {
                let module = unsafe { LoadLibraryA(dll.as_ptr().cast()) };
                if module.is_null() {
                    continue;
                }
                let get = unsafe { GetProcAddress(module, c"XInputGetState".as_ptr().cast()) };
                if get.is_null() {
                    continue;
                }
                let set = unsafe { GetProcAddress(module, c"XInputSetState".as_ptr().cast()) };
                return Some(XInputApi {
                    get_state: unsafe { std::mem::transmute(get) },
                    set_state: (!set.is_null()).then(|| unsafe { std::mem::transmute(set) }),
                });
            }
            None
        })
        .as_ref()
    }

    fn normalize_axis(value: i16) -> f32 {
        if value >= 0 {
            f32::from(value) / 32767.0
        } else {
            f32::from(value) / 32768.0
        }
    }

    fn normalize_state(pad: XInputGamepad) -> ControllerState {
        let mut buttons = 0u32;
        for (xi_bit, our_bit) in [
            (0x0001u16, UP),
            (0x0002, DOWN),
            (0x0004, LEFT),
            (0x0008, RIGHT),
            (0x0010, MENU),
            (0x0020, VIEW),
            (0x0040, LEFT_STICK),
            (0x0080, RIGHT_STICK),
            (0x0100, LEFT_SHOULDER),
            (0x0200, RIGHT_SHOULDER),
            (0x1000, A),
            (0x2000, B),
            (0x4000, X),
            (0x8000, Y),
        ] {
            if pad.wButtons & xi_bit != 0 {
                buttons |= our_bit;
            }
        }
        ControllerState {
            buttons,
            left_trigger: f32::from(pad.bLeftTrigger) / 255.0,
            right_trigger: f32::from(pad.bRightTrigger) / 255.0,
            left_x: normalize_axis(pad.sThumbLX),
            left_y: normalize_axis(pad.sThumbLY),
            right_x: normalize_axis(pad.sThumbRX),
            right_y: normalize_axis(pad.sThumbRY),
        }
    }

    pub struct Controllers {
        connected_mask: u8,
    }

    impl Controllers {
        pub fn new() -> Self {
            Self { connected_mask: 0 }
        }

        pub fn poll(&mut self) -> ControllerState {
            self.connected(true)
                .into_iter()
                .next()
                .map_or_else(ControllerState::default, |(_, state)| state)
        }

        pub fn connected(&mut self, _active: bool) -> Vec<(u64, ControllerState)> {
            let Some(api) = xinput_api() else {
                self.connected_mask = 0;
                return Vec::new();
            };
            let mut out = Vec::new();
            let mut mask = 0u8;
            for slot in 0..4u32 {
                let mut raw = XInputState::default();
                if unsafe { (api.get_state)(slot, &mut raw) } == 0 {
                    mask |= 1 << slot;
                    out.push((u64::from(slot) + 1, normalize_state(raw.Gamepad)));
                }
            }
            self.connected_mask = mask;
            out
        }

        pub fn rumble(&mut self, id: u64, low: u16, high: u16) {
            let Some(slot) = id.checked_sub(1).filter(|&s| s < 4) else {
                return;
            };
            let Some(api) = xinput_api() else {
                return;
            };
            if let Some(set_state) = api.set_state {
                let vibration = XInputVibration {
                    wLeftMotorSpeed: low,
                    wRightMotorSpeed: high,
                };
                unsafe { set_state(slot as u32, &vibration) };
            }
        }

        pub fn is_sony(&self, _id: u64) -> bool {
            false
        }

        pub fn is_nintendo(&self, _id: u64) -> bool {
            false
        }

        pub fn is_readable(&self, id: u64) -> bool {
            let Some(slot) = id.checked_sub(1).filter(|&s| s < 4) else {
                return false;
            };
            (self.connected_mask & (1 << slot)) != 0
        }

        pub fn create_pressed(&mut self, _ids: &[Option<u64>; 4]) -> [bool; 4] {
            [false; 4]
        }
    }

    impl Default for Controllers {
        fn default() -> Self {
            Self::new()
        }
    }

    pub mod audio {
        use std::io;
        use std::path::Path;

        pub struct Backend;

        impl Backend {
            pub fn load() -> io::Result<Self> {
                Err(io::Error::from(io::ErrorKind::Unsupported))
            }
        }

        pub fn usb_card(_sys: &Path, _pad: &super::pad::Found) -> Option<u32> {
            None
        }

        pub struct Player<'a> {
            _marker: std::marker::PhantomData<&'a ()>,
        }

        impl<'a> Player<'a> {
            pub fn open(_backend: &'a Backend, _card: u32, _rate: u32) -> io::Result<Option<Self>> {
                Ok(None)
            }

            pub fn play(
                &mut self,
                _buffer: &mut [[f32; 4]],
                _fill: impl FnMut(&mut [[f32; 4]]),
            ) -> io::Result<usize> {
                Ok(0)
            }
        }
    }

    pub mod pad {
        use std::io;
        use std::path::{Path, PathBuf};

        pub const KEY_BYTES: usize = 0x300 / 8;
        pub const ABS_BYTES: usize = 0x40 / 8;
        pub const EV_BYTES: usize = 0x20 / 8;

        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct AbsInfo {
            pub value: i32,
            pub minimum: i32,
            pub maximum: i32,
        }

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Kind {
            Xbox,
            DualSense,
            DualSenseEdge,
            DualShock4,
            Switch,
            SteamController2015,
            SteamController2026,
            Ultimate2,
            Generic,
        }

        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct Found {
            pub path: PathBuf,
            pub event: PathBuf,
            pub name: String,
            pub kind: Kind,
            pub bus: u16,
            pub rumble: bool,
            pub keyboard_joystick: bool,
            pub hidraw: Option<PathBuf>,
        }

        impl Found {
            pub fn is_usb(&self) -> bool {
                true
            }

            pub fn has_hid_rumble(&self) -> bool {
                false
            }
        }

        pub fn scan(_dev: &Path, _sys: &Path) -> Vec<Found> {
            let Some(api) = super::xinput_api() else {
                return Vec::new();
            };
            let mut found = Vec::new();
            for slot in 0..4u32 {
                let mut raw = super::XInputState::default();
                if unsafe { (api.get_state)(slot, &mut raw) } == 0 {
                    found.push(Found {
                        path: PathBuf::from(format!("xinput:{slot}")),
                        event: PathBuf::from(format!("xinput:{slot}")),
                        name: format!("XInput Controller #{}", slot + 1),
                        kind: Kind::Xbox,
                        bus: 0x0003,
                        rumble: api.set_state.is_some(),
                        keyboard_joystick: false,
                        hidraw: None,
                    });
                }
            }
            found
        }

        pub fn access_problem(_found: &Found) -> Option<String> {
            None
        }

        pub(crate) fn stop_active_hid_rumble() {}

        pub struct Pad;

        impl Pad {
            pub fn open(_found: Found) -> io::Result<Self> {
                Err(io::Error::from(io::ErrorKind::Unsupported))
            }

            pub fn has_outputs(&self) -> bool {
                false
            }

            pub fn set_outputs(&mut self, _out: &crate::input::report::Output) -> io::Result<()> {
                Ok(())
            }
        }
    }

    pub mod steam {
        #[derive(Clone, Copy, Debug, Default)]
        pub struct Report;

        pub struct Controller;
    }
}
