use std::collections::BTreeMap;
use std::fs::File;
use std::io::{PipeReader, PipeWriter, Write};
#[cfg(unix)]
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(not(unix))]
type RawFd = i32;
#[cfg(not(unix))]
type OwnedFd = File;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde::Serialize;

use super::failure::{At, Failure};

const DRIVER_PREFIXES: [&str; 5] = ["RADV_", "ACO_", "MESA_", "AMD_", "__GL_"];
const DRIVER_VARIABLES: [&str; 12] = [
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "VK_ADD_DRIVER_FILES",
    "VK_INSTANCE_LAYERS",
    "VK_LOADER_DRIVERS_SELECT",
    "VK_LOADER_DRIVERS_DISABLE",
    "VK_LOADER_LAYERS_ENABLE",
    "VK_LOADER_LAYERS_DISABLE",
    "MANGOHUD",
    "MANGOHUD_CONFIG",
    "MANGOHUD_CONFIGFILE",
    "DISABLE_MANGOHUD",
];

pub fn driver_variable(key: &str) -> bool {
    DRIVER_PREFIXES.iter().any(|prefix| key.starts_with(prefix)) || DRIVER_VARIABLES.contains(&key)
}

pub struct Unit {
    pub name: String,
    pub memory_mib: u64,
    pub swap: crate::settings::Memory,
    pub stop_within_s: Option<u32>,
}

pub struct Spec<H> {
    pub unit: Option<Unit>,
    pub exe: PathBuf,
    pub command: &'static str,
    pub env: BTreeMap<String, String>,
    pub handoff: H,
    pub channel: bool,
    pub inherit: Vec<RawFd>,
    pub tail: Vec<String>,
}

pub struct Prepared {
    pub command: Command,
    pub handoff: OwnedFd,
    pub channel: Option<(PipeReader, PipeWriter)>,
}

#[cfg(unix)]
fn memfd(bytes: &[u8]) -> Result<OwnedFd, Failure> {
    let fd = unsafe { libc::memfd_create(c"pengvin-handoff".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error()).at("memfd_create");
    }
    let mut file = File::from(unsafe { OwnedFd::from_raw_fd(fd) });
    file.write_all(bytes).at("the handoff")?;
    Ok(file.into())
}

#[cfg(not(unix))]
fn memfd(bytes: &[u8]) -> Result<OwnedFd, Failure> {
    let mut file = tempfile::tempfile().at("memfd")?;
    file.write_all(bytes).at("the handoff")?;
    Ok(file)
}

impl<H: Serialize> Spec<H> {
    pub fn prepare(&self) -> Result<Prepared, Failure> {
        let bytes = serde_json::to_vec(&self.handoff).map_err(|error| Failure::Tool(format!("the handoff: {error}")))?;
        let handoff = memfd(&bytes)?;
        let channel = if self.channel { Some(std::io::pipe().at("a pipe")?) } else { None };
#[cfg(unix)]
        let mut command = match &self.unit {
            Some(unit) => {
                let mut command = Command::new("systemd-run");
                command
                    .args(["--user", "--scope", "--collect", "--quiet", "--unit", &unit.name])
                    .args(["-p", &format!("MemoryMax={}M", unit.memory_mib)])
                    .args(["-p", &format!("MemorySwapMax={}M", unit.swap.mib())]);
                if let Some(seconds) = unit.stop_within_s {
                    command.args(["-p", &format!("TimeoutStopSec={seconds}")]);
                }
                command.arg("--").arg(&self.exe);
                command
            }
            None => Command::new(&self.exe),
        };
        #[cfg(not(unix))]
        let mut command = Command::new(&self.exe);
        #[cfg(unix)]
        {
            command.arg(self.command).arg("--handoff-fd").arg(handoff.as_raw_fd().to_string());
            let mut inherited: Vec<RawFd> = vec![handoff.as_raw_fd()];
            inherited.extend(&self.inherit);
            if let Some((_, writer)) = &channel {
                command.arg("--channel-fd").arg(writer.as_raw_fd().to_string());
                inherited.push(writer.as_raw_fd());
            }
            if !self.tail.is_empty() {
                command.arg("--").args(&self.tail);
            }
            for (key, _) in std::env::vars_os() {
                if key.to_str().is_some_and(driver_variable) {
                    command.env_remove(key);
                }
            }
            command.envs(&self.env).stdin(Stdio::null()).process_group(0);
            unsafe {
                command.pre_exec(move || {
                    for fd in &inherited {
                        if libc::fcntl(*fd, libc::F_SETFD, 0) < 0 {
                            return Err(std::io::Error::last_os_error());
                        }
                    }
                    Ok(())
                });
            }
        }
        #[cfg(not(unix))]
        {
            use std::io::Seek;
            use std::os::windows::io::AsRawHandle;
            unsafe extern "system" {
                fn SetHandleInformation(
                    h_object: *mut std::ffi::c_void,
                    dw_mask: u32,
                    dw_flags: u32,
                ) -> i32;
            }
            const HANDLE_FLAG_INHERIT: u32 = 1;
            let make_inheritable = |handle: *mut std::ffi::c_void| -> Result<(), Failure> {
                // SAFETY: valid OS handle owned for `command.spawn()` inheritance.
                if unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
                    return Err(std::io::Error::last_os_error()).at("SetHandleInformation");
                }
                Ok(())
            };
            let mut handoff = handoff;
            handoff.rewind().at("the handoff")?;
            make_inheritable(handoff.as_raw_handle())?;
            for &fd in &self.inherit {
                make_inheritable(fd as u32 as usize as *mut std::ffi::c_void)?;
            }
            command
                .arg(self.command)
                .arg("--handoff-fd")
                .arg((handoff.as_raw_handle() as isize).to_string());
            if let Some((_, writer)) = &channel {
                make_inheritable(writer.as_raw_handle())?;
                command
                    .arg("--channel-fd")
                    .arg((writer.as_raw_handle() as isize).to_string());
            }
            if !self.tail.is_empty() {
                command.arg("--").args(&self.tail);
            }
            for (key, _) in std::env::vars_os() {
                if key.to_str().is_some_and(driver_variable) {
                    command.env_remove(key);
                }
            }
            command.envs(&self.env).stdin(Stdio::null());
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                command.creation_flags(CREATE_NO_WINDOW);
            }
            return Ok(Prepared { command, handoff, channel });
        }
        Ok(Prepared { command, handoff, channel })
    }
}

pub fn shown(command: &Command) -> String {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|part| part.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}
