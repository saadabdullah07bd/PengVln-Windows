
use std::io;
use std::ops::Range;

use super::Access;
use crate::sys::page_size;

#[derive(Debug)]
pub struct Mapping {
    at: usize,
    len: usize,
    readable: bool,
    writable: bool,
}

#[cfg(windows)]
fn win_protect(access: Access) -> u32 {
    use windows_sys::Win32::System::Memory::{
        PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE,
    };
    match access {
        Access::None => PAGE_NOACCESS,
        Access::Read => PAGE_READONLY,
        Access::ReadWrite => PAGE_READWRITE,
        Access::ReadExecute => PAGE_EXECUTE_READ,
        Access::ReadWriteExecute => PAGE_EXECUTE_READWRITE,
    }
}

impl Mapping {
    pub fn anonymous(len: usize, access: Access) -> io::Result<Mapping> {
        let len = len
            .checked_next_multiple_of(page_size())
            .filter(|&len| len > 0)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        #[cfg(unix)]
        let at = {
            let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE;
            // SAFETY: without MAP_FIXED the kernel picks an address where nothing is mapped, so
            // this replaces nothing; the result is a fresh mapping no one else refers to.
            let at =
                unsafe { libc::mmap(std::ptr::null_mut(), len, access.bits(), flags, -1, 0) };
            if at == libc::MAP_FAILED {
                return Err(io::Error::last_os_error());
            }
            at as usize
        };
        #[cfg(windows)]
        let at = {
            use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, VirtualAlloc};
            // SAFETY: `lpAddress` is null so the OS chooses a fresh, unaliased region.
            let at = unsafe {
                VirtualAlloc(
                    std::ptr::null(),
                    len,
                    MEM_COMMIT | MEM_RESERVE,
                    win_protect(access),
                )
            };
            if at.is_null() {
                return Err(io::Error::last_os_error());
            }
            at as usize
        };
        let (readable, writable) = slices(access);
        Ok(Mapping {
            at,
            len,
            readable,
            writable,
        })
    }

    /// Gives the pages of `range` (offsets into the mapping; the start page-aligned) `access`.
    /// A range reaching past the mapping is refused (`InvalidInput`) before the kernel is asked.
    pub fn protect(&mut self, range: Range<usize>, access: Access) -> io::Result<()> {
        if range.start > range.end || range.end > self.len {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        #[cfg(unix)]
        // SAFETY: the range lies inside this mapping (checked above), whose pages only this value
        // owns; `&mut self` means no slice of it is borrowed while the protection changes.
        let ok = unsafe {
            libc::mprotect(
                (self.at + range.start) as *mut libc::c_void,
                range.len(),
                access.bits(),
            ) == 0
        };
        #[cfg(windows)]
        let ok = {
            use windows_sys::Win32::System::Memory::VirtualProtect;
            let mut old = 0u32;
            // SAFETY: range lies inside this mapping and `&mut self` guarantees exclusive access.
            unsafe {
                VirtualProtect(
                    (self.at + range.start) as *const _,
                    range.len(),
                    win_protect(access),
                    &mut old,
                ) != 0
            }
        };
        let (readable, writable) = slices(access);
        if !ok {
            let error = io::Error::last_os_error();
            // The kernel may refuse partway, its earlier pages already given `access`.
            self.readable &= readable;
            self.writable &= writable;
            return Err(error);
        }
        if range == (0..self.len) {
            (self.readable, self.writable) = (readable, writable);
        } else {
            self.readable &= readable;
            self.writable &= writable;
        }
        Ok(())
    }

    pub fn addr(&self) -> usize {
        self.at
    }

    pub fn as_slice(&self) -> Option<&[u8]> {
        // SAFETY: `len` bytes from `at` are this mapping's, readable (checked), private, and
        // written through Rust only by `as_mut_slice`, which needs `&mut self`.
        self.readable
            .then(|| unsafe { std::slice::from_raw_parts(self.at as *const u8, self.len) })
    }

    pub fn as_mut_slice(&mut self) -> Option<&mut [u8]> {
        // SAFETY: as `as_slice`, writable too (checked), and `&mut self` makes this borrow the
        // only one.
        self.writable
            .then(|| unsafe { std::slice::from_raw_parts_mut(self.at as *mut u8, self.len) })
    }
}

fn slices(access: Access) -> (bool, bool) {
    (
        matches!(access, Access::Read | Access::ReadWrite),
        access == Access::ReadWrite,
    )
}

impl Drop for Mapping {
    fn drop(&mut self) {
        #[cfg(unix)]
        // SAFETY: exactly the pages the kernel mapped for this value; `&mut self` means nothing
        // borrows them any more.
        unsafe {
            libc::munmap(self.at as *mut libc::c_void, self.len)
        };
        #[cfg(windows)]
        // SAFETY: `self.at` was allocated with `VirtualAlloc(..., MEM_RESERVE)` and `dwSize` must be 0 for `MEM_RELEASE`.
        unsafe {
            windows_sys::Win32::System::Memory::VirtualFree(
                self.at as *mut _,
                0,
                windows_sys::Win32::System::Memory::MEM_RELEASE,
            );
        }
    }
}
