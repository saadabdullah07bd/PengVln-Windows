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

    pub fn connector_display_names() -> HashMap<String, String> {
        HashMap::new()
    }

    pub fn connected_connectors() -> Vec<ConnectorInfo> {
        Vec::new()
    }
}

pub mod fault {
    use std::ffi::c_int;

    pub const SIGNALS: [c_int; 0] = [];
    pub const ALTERNATE_STACK: usize = 64 * 1024;

    pub fn collect_signal() -> c_int {
        0
    }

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

    pub type Consumer = unsafe fn(sig: c_int, info: &(), uc: &mut ()) -> bool;

    pub fn register(_place: Order, _signals: &[c_int], _consumer: Consumer) -> Result<(), String> {
        Ok(())
    }

    pub fn install() -> Result<(), String> {
        Ok(())
    }

    pub fn alternate_stack() -> Result<(), String> {
        Ok(())
    }

    pub fn guard_thread(region: [usize; 3]) -> Result<[usize; 3], String> {
        Ok(region)
    }

    pub fn took() -> [usize; 3] {
        [0, 0, 0]
    }

    pub fn traps() -> u64 {
        0
    }

    pub fn guard(_start: usize, _end: usize, _exit: usize) -> Result<(), String> {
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
        Err("network namespace isolation is not supported on Windows".to_owned())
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
    use crate::input::ControllerState;
    use std::path::Path;

    pub struct Controllers;

    impl Controllers {
        pub fn new() -> Self {
            Self
        }

        pub fn poll(&mut self) -> ControllerState {
            ControllerState::default()
        }

        pub fn connected(&mut self, _active: bool) -> Vec<(u64, ControllerState)> {
            Vec::new()
        }

        pub fn rumble(&mut self, _id: u64, _low: u16, _high: u16) {}

        pub fn is_sony(&self, _id: u64) -> bool {
            false
        }

        pub fn is_nintendo(&self, _id: u64) -> bool {
            false
        }

        pub fn is_readable(&self, _id: u64) -> bool {
            false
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
                false
            }

            pub fn has_hid_rumble(&self) -> bool {
                false
            }
        }

        pub fn scan(_dev: &Path, _sys: &Path) -> Vec<Found> {
            Vec::new()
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
