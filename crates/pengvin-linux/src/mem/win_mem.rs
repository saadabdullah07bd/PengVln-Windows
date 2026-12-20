use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_DECOMMIT, MEM_FREE, MEM_MAPPED, MEM_PRIVATE, MEM_RELEASE, MEM_RESERVE,
    MEMORY_BASIC_INFORMATION, PAGE_NOACCESS, PAGE_READWRITE, VirtualAlloc, VirtualFree,
    VirtualProtect, VirtualQuery,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use super::PAGE;

pub(crate) const GRANULARITY: usize = 64 << 10;

const MEM_RESERVE_PLACEHOLDER: u32 = 0x0004_0000;
const MEM_REPLACE_PLACEHOLDER: u32 = 0x0000_4000;
const MEM_PRESERVE_PLACEHOLDER: u32 = 0x0000_0002;
const MEM_COALESCE_PLACEHOLDERS: u32 = 0x0000_0001;
const FILE_MAP_ALL_ACCESS: u32 = 0x000F_001F;

type FnVirtualAlloc2 = unsafe extern "system" fn(
    process: *mut c_void,
    base_address: *const c_void,
    size: usize,
    allocation_type: u32,
    page_protection: u32,
    extended_parameters: *mut c_void,
    parameter_count: u32,
) -> *mut c_void;

type FnMapViewOfFile3 = unsafe extern "system" fn(
    file_mapping: *mut c_void,
    process: *mut c_void,
    base_address: *const c_void,
    offset: u64,
    view_size: usize,
    allocation_type: u32,
    page_protection: u32,
    extended_parameters: *mut c_void,
    parameter_count: u32,
) -> *mut c_void;

type FnUnmapViewOfFile2 = unsafe extern "system" fn(
    process: *mut c_void,
    base_address: *const c_void,
    unmap_flags: u32,
) -> i32;

unsafe extern "system" {
    fn LoadLibraryA(lp_lib_file_name: *const u8) -> *mut c_void;
    fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *mut c_void;
    fn GetLastError() -> u32;
    fn CreateFileMappingW(
        h_file: *mut c_void,
        lp_file_mapping_attributes: *const c_void,
        fl_protect: u32,
        dw_maximum_size_high: u32,
        dw_maximum_size_low: u32,
        lp_name: *const u16,
    ) -> *mut c_void;
    fn MapViewOfFile(
        h_file_mapping_object: *mut c_void,
        dw_desired_access: u32,
        dw_file_offset_high: u32,
        dw_file_offset_low: u32,
        dw_number_of_bytes_to_map: usize,
    ) -> *mut c_void;
    fn UnmapViewOfFile(lp_base_address: *const c_void) -> i32;
}

struct KernelBaseApi {
    virtual_alloc2: FnVirtualAlloc2,
    map_view_of_file3: FnMapViewOfFile3,
    unmap_view_of_file2: FnUnmapViewOfFile2,
}

fn api() -> Option<&'static KernelBaseApi> {
    static API: OnceLock<Option<KernelBaseApi>> = OnceLock::new();
    API.get_or_init(|| {
        // SAFETY: `kernelbase.dll` is loaded in every modern Windows process; resolving standard
        // Windows 10 1803+ virtual memory functions by exact signature.
        unsafe {
            let module = LoadLibraryA(c"kernelbase.dll".as_ptr().cast());
            if module.is_null() {
                return None;
            }
            let va2 = GetProcAddress(module, c"VirtualAlloc2".as_ptr().cast());
            let mv3 = GetProcAddress(module, c"MapViewOfFile3".as_ptr().cast());
            let uv2 = GetProcAddress(module, c"UnmapViewOfFile2".as_ptr().cast());
            if va2.is_null() || mv3.is_null() || uv2.is_null() {
                return None;
            }
            Some(KernelBaseApi {
                virtual_alloc2: std::mem::transmute::<*mut c_void, FnVirtualAlloc2>(va2),
                map_view_of_file3: std::mem::transmute::<*mut c_void, FnMapViewOfFile3>(mv3),
                unmap_view_of_file2: std::mem::transmute::<*mut c_void, FnUnmapViewOfFile2>(uv2),
            })
        }
    })
    .as_ref()
}

fn query_mbi(at: usize) -> Option<MEMORY_BASIC_INFORMATION> {
    let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: `mbi` is valid for writes of `size_of::<MEMORY_BASIC_INFORMATION>()`.
    let ret = unsafe { VirtualQuery(at as *const _, &raw mut mbi, size_of_val(&mbi)) };
    (ret != 0 && mbi.RegionSize != 0).then_some(mbi)
}

/// Finds the end address of the contiguous OS allocation (`AllocationBase`) starting around `at`.
fn allocation_end(alloc_base: usize) -> usize {
    let mut cur = alloc_base;
    while let Some(mbi) = query_mbi(cur) {
        if mbi.State == MEM_FREE || mbi.AllocationBase as usize != alloc_base {
            break;
        }
        cur = (mbi.BaseAddress as usize).saturating_add(mbi.RegionSize);
    }
    cur
}

/// If `[at, end)` overlaps the interior of any mapped section view (`MEM_MAPPED`) that extends
/// beyond `at` or `end`, returns `(view_base, view_end)` for each overhanging view and unmaps it
/// while preserving its placeholder so the caller can perform its operation and remap any
/// surviving non-overwritten subranges from `Table.runs`.
pub(crate) fn split_overhanging_mapped_views(at: usize, end: usize) -> Result<Vec<(usize, usize)>, i32> {
    if at >= end {
        return Ok(Vec::new());
    }
    let Some(fns) = api() else {
        return Err(libc::ENOSYS);
    };
    let mut unmapped = Vec::new();
    for probe in [at, end - 1] {
        let Some(mbi) = query_mbi(probe) else {
            continue;
        };
        if mbi.State != MEM_FREE && mbi.Type == MEM_MAPPED {
            let v_base = mbi.AllocationBase as usize;
            let v_end = allocation_end(v_base);
            if (v_base < at || v_end > end)
                && !unmapped.iter().any(|&(b, _)| b == v_base)
            {
                // SAFETY: `v_base` is a section view mapped via `MapViewOfFile3` over a placeholder.
                let ok = unsafe {
                    (fns.unmap_view_of_file2)(
                        GetCurrentProcess() as *mut _,
                        v_base as *const _,
                        MEM_PRESERVE_PLACEHOLDER,
                    )
                };
                if ok == 0 {
                    return Err(unsafe { GetLastError() } as i32);
                }
                unmapped.push((v_base, v_end));
            }
        }
    }
    Ok(unmapped)
}

/// Reserves address space as a `MEM_RESERVE_PLACEHOLDER` whenever aligned to 64 KiB (or at 0,
/// where Windows rounds placeholders up to 64 KiB granularity). Falls back to plain `MEM_RESERVE`
/// only for sub-64 KiB explicit non-zero addresses.
pub(crate) fn reserve_space(at: usize, len: usize) -> usize {
    if (at == 0 || at.is_multiple_of(GRANULARITY))
        && (at == 0 || len.is_multiple_of(GRANULARITY))
        && let Some(fns) = api()
    {
        let reserve_len = if at == 0 {
            len.next_multiple_of(GRANULARITY)
        } else {
            len
        };
        // SAFETY: reserves placeholder VA; does not touch committed memory.
        let got = unsafe {
            (fns.virtual_alloc2)(
                null_mut(),
                if at == 0 { null() } else { at as *const _ },
                reserve_len,
                MEM_RESERVE | MEM_RESERVE_PLACEHOLDER,
                PAGE_NOACCESS,
                null_mut(),
                0,
            )
        };
        if !got.is_null() {
            return got as usize;
        }
    }
    // SAFETY: fallback plain virtual reservation.
    unsafe { VirtualAlloc(at as *const _, len, MEM_RESERVE, PAGE_NOACCESS) as usize }
}

/// Commits `[at, at + len)` as anonymous private memory with `win_prot`, converting any 64 KiB
/// placeholder chunks covering it to normal private `MEM_RESERVE` regions first if needed.
pub(crate) fn commit_anon(at: usize, len: usize, win_prot: u32) -> usize {
    // Fast path: already inside one normal private reservation (or already committed).
    let got = unsafe { VirtualAlloc(at as *const _, len, MEM_COMMIT, win_prot) as usize };
    if got == at {
        return got;
    }
    let Some(fns) = api() else {
        return 0;
    };
    let b64 = at & !(GRANULARITY - 1);
    let Some(end) = at.checked_add(len) else {
        return 0;
    };
    let Some(e64) = end.checked_next_multiple_of(GRANULARITY) else {
        return 0;
    };
    // Convert any placeholder covering 64 KiB blocks in `[b64, e64)` into individual 64 KiB private
    // reservations so future store mappings in adjacent 64 KiB blocks stay unaffected.
    let mut c = b64;
    while c < e64 {
        let Some(mbi) = query_mbi(c) else {
            break;
        };
        if mbi.State == MEM_RESERVE && mbi.Type == MEM_PRIVATE {
            let alloc_base = mbi.AllocationBase as usize;
            let reg_end = (mbi.BaseAddress as usize).saturating_add(mbi.RegionSize);
            if alloc_base < c || reg_end > c + GRANULARITY {
                unsafe {
                    VirtualFree(c as *mut _, GRANULARITY, MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER)
                };
            }
            unsafe {
                (fns.virtual_alloc2)(
                    null_mut(),
                    c as *const _,
                    GRANULARITY,
                    MEM_RESERVE | MEM_REPLACE_PLACEHOLDER,
                    PAGE_NOACCESS,
                    null_mut(),
                    0,
                )
            };
        }
        c += GRANULARITY;
    }
    // Commit per `AllocationBase` region: Windows `VirtualAlloc(MEM_COMMIT)` refuses ranges that
    // span multiple `AllocationBase` blocks with `ERROR_INVALID_ADDRESS` (487).
        let mut cursor = at;
    while cursor < end {
        let Some(mbi) = query_mbi(cursor) else {
            tracing::error!(
                at = format_args!("{at:#x}"),
                len,
                cursor = format_args!("{cursor:#x}"),
                err = unsafe { GetLastError() },
                "win_mem::commit_anon: VirtualQuery failed"
            );
            return 0;
        };
        let reg_end = (mbi.BaseAddress as usize).saturating_add(mbi.RegionSize);
        let next = reg_end.min(end);
        let step_got =
            unsafe { VirtualAlloc(cursor as *const _, next - cursor, MEM_COMMIT, win_prot) as usize };
        if step_got != cursor {
            let err = unsafe { GetLastError() };
            tracing::error!(
                at = format_args!("{at:#x}"),
                len,
                cursor = format_args!("{cursor:#x}"),
                next = format_args!("{next:#x}"),
                mbi_base = format_args!("{:#x}", mbi.BaseAddress as usize),
                mbi_alloc_base = format_args!("{:#x}", mbi.AllocationBase as usize),
                mbi_size = mbi.RegionSize,
                mbi_state = format_args!("{:#x}", mbi.State),
                mbi_type = format_args!("{:#x}", mbi.Type),
                mbi_protect = format_args!("{:#x}", mbi.Protect),
                err,
                "win_mem::commit_anon: step VirtualAlloc(MEM_COMMIT) failed"
            );
            return 0;
        }
        cursor = next;
    }
    at
}

/// Returns committed private pages or mapped section views in `[at, at + len)` back to reserved
/// state (`MAP_FIXED` equivalent of `hold_at`).
pub(crate) fn return_to_reserved(at: usize, len: usize) -> usize {
    let Some(end) = at.checked_add(len) else {
        return 0;
    };
    let proc = unsafe { GetCurrentProcess() };
    let mut cursor = at;
    while cursor < end {
        let Some(mbi) = query_mbi(cursor) else {
            return 0;
        };
        if mbi.State == MEM_FREE {
            return 0;
        }
        if mbi.Type == MEM_MAPPED {
            let Some(fns) = api() else {
                return 0;
            };
            let v_base = mbi.AllocationBase as usize;
            let v_end = allocation_end(v_base);
            if v_base < at || v_end > end {
                return 0;
            }
            let ok = unsafe {
                (fns.unmap_view_of_file2)(proc as *mut _, v_base as *const _, MEM_PRESERVE_PLACEHOLDER)
            };
            if ok == 0 {
                return 0;
            }
            cursor = v_end.min(end);
        } else {
            let reg_end = (mbi.BaseAddress as usize).saturating_add(mbi.RegionSize);
            let next = reg_end.min(end);
            if mbi.State == MEM_COMMIT
                && unsafe { VirtualFree(cursor as *mut _, next - cursor, MEM_DECOMMIT) } == 0
            {
                return 0;
            }
            cursor = next;
        }
    }
    at
}

/// Completely releases OS mappings/placeholders/reservations covering `[at, at + len)`.
pub(crate) fn release_range(at: usize, len: usize) -> bool {
    let Some(end) = at.checked_add(len.max(PAGE)) else {
        return false;
    };
    let proc = unsafe { GetCurrentProcess() };
    let mut cursor = at;
    let mut ok = true;
    while cursor < end {
        let Some(mbi) = query_mbi(cursor) else {
            break;
        };
        let reg_end = (mbi.BaseAddress as usize).saturating_add(mbi.RegionSize);
        if mbi.State == MEM_FREE {
            cursor = reg_end;
            continue;
        }
        let base = mbi.AllocationBase as usize;
        let alloc_end = allocation_end(base);
        if mbi.Type == MEM_MAPPED {
            if let Some(fns) = api() {
                if unsafe { (fns.unmap_view_of_file2)(proc as *mut _, base as *const _, 0) } == 0 {
                    ok = false;
                }
            } else {
                ok = false;
            }
        } else if unsafe { VirtualFree(base as *mut _, 0, MEM_RELEASE) } == 0 {
            ok = false;
        }
        cursor = alloc_end.max(cursor + PAGE);
    }
    ok
}

/// Changes page protection across `[at, at + len)`, walking OS region boundaries cleanly because
/// Windows `VirtualProtect` fails if a range crosses distinct `AllocationBase`s.
pub(crate) fn protect_range(at: usize, len: usize, win_prot: u32) -> std::io::Result<()> {
    let Some(end) = at.checked_add(len) else {
        return Err(std::io::Error::from_raw_os_error(libc::EINVAL));
    };
    let mut cursor = at;
    while cursor < end {
        let Some(mbi) = query_mbi(cursor) else {
            return Err(std::io::Error::last_os_error());
        };
        let reg_end = (mbi.BaseAddress as usize).saturating_add(mbi.RegionSize);
        let next = reg_end.min(end);
        let mut old = 0u32;
        if unsafe { VirtualProtect(cursor as *const _, next - cursor, win_prot, &mut old) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        cursor = next;
    }
    Ok(())
}

/// Ensures `[at, at + span64)` is a single clean placeholder (splitting surrounding placeholders,
/// unmapping any contained `MEM_MAPPED` views, converting contained 64 KiB `MEM_PRIVATE` blocks,
/// and coalescing adjacent placeholders across `[at, at + span64)`).
fn ensure_placeholder(fns: &KernelBaseApi, at: usize, span64: usize) -> Result<(), i32> {
    let end = at + span64;
    let proc = unsafe { GetCurrentProcess() };
    let mut cursor = at;
    let mut count = 0usize;
    while cursor < end {
        let Some(mbi) = query_mbi(cursor) else {
            return Err(unsafe { GetLastError() } as i32);
        };
        let reg_base = mbi.BaseAddress as usize;
        let reg_end = reg_base.saturating_add(mbi.RegionSize);
        if mbi.State == MEM_FREE {
            let gap = reg_end.min(end) - cursor;
            let got = unsafe {
                (fns.virtual_alloc2)(
                    null_mut(),
                    cursor as *const _,
                    gap,
                    MEM_RESERVE | MEM_RESERVE_PLACEHOLDER,
                    PAGE_NOACCESS,
                    null_mut(),
                    0,
                )
            };
            if got.is_null() {
                return Err(unsafe { GetLastError() } as i32);
            }
            count += 1;
            cursor += gap;
            continue;
        }
        if mbi.Type == MEM_MAPPED {
            let v_base = mbi.AllocationBase as usize;
            let v_end = allocation_end(v_base);
            if v_base < at || v_end > end {
                return Err(libc::EBUSY);
            }
            if unsafe {
                (fns.unmap_view_of_file2)(proc as *mut _, v_base as *const _, MEM_PRESERVE_PLACEHOLDER)
            } == 0
            {
                return Err(unsafe { GetLastError() } as i32);
            }
            count += 1;
            cursor = v_end.min(end);
            continue;
        }
        // `MEM_PRIVATE`: check whether `[cursor, next)` is part of a placeholder or normal private.
        let alloc_base = mbi.AllocationBase as usize;
        let alloc_end = allocation_end(alloc_base);
        let next = alloc_end.min(end);
        let piece_len = next - cursor;
        if alloc_base < cursor || alloc_end > next {
            // Try splitting out `[cursor, next)` assuming placeholder.
            if unsafe {
                VirtualFree(
                    cursor as *mut _,
                    piece_len,
                    MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER,
                )
            } != 0
            {
                count += 1;
                cursor = next;
                continue;
            }
        }
        // Either it is an exact-size placeholder (`alloc_base == cursor && alloc_end == next`) OR
        // a normal private allocation (`VirtualAlloc(MEM_RESERVE | MEM_COMMIT)` or converted block).
        // If already an uncommitted `MEM_RESERVE`, test coalescing / leave it if it's a placeholder;
        // if it's `MEM_COMMIT` (like `pages_shown_in_place`!) or `VirtualFree(COALESCE)` refuses,
        // release `[alloc_base, alloc_end)` and recreate as placeholder when safely within bounds.
        if mbi.State == MEM_COMMIT && alloc_base >= at && alloc_end <= end {
            if unsafe { VirtualFree(alloc_base as *mut _, 0, MEM_RELEASE) } == 0 {
                return Err(unsafe { GetLastError() } as i32);
            }
            let got = unsafe {
                (fns.virtual_alloc2)(
                    null_mut(),
                    alloc_base as *const _,
                    alloc_end - alloc_base,
                    MEM_RESERVE | MEM_RESERVE_PLACEHOLDER,
                    PAGE_NOACCESS,
                    null_mut(),
                    0,
                )
            };
            if got.is_null() {
                return Err(unsafe { GetLastError() } as i32);
            }
            count += 1;
            cursor = alloc_end;
            continue;
        }
        // Even if State == MEM_RESERVE, it might be a non-placeholder private `MEM_RESERVE` (e.g.
        // previously committed and decommitted 64 KiB block). We only know if `MapViewOfFile3`
        // accepts it; if we coalesce later or replace below, handle cleanly.
        count += 1;
        cursor = next;
    }
    if count > 1
        && unsafe { VirtualFree(at as *mut _, span64, MEM_RELEASE | MEM_COALESCE_PLACEHOLDERS) } == 0
    {
        // One or more subregions inside `[at, end)` were non-placeholder `MEM_PRIVATE` `MEM_RESERVE`.
        // Convert each `MEM_PRIVATE` `AllocationBase` contained within `[at, end)` to a placeholder,
        // then coalesce once more.
        let mut c = at;
        while c < end {
            let Some(mbi) = query_mbi(c) else {
                break;
            };
            if mbi.State == MEM_FREE {
                c = (mbi.BaseAddress as usize).saturating_add(mbi.RegionSize);
                continue;
            }
            let base = mbi.AllocationBase as usize;
            let a_end = allocation_end(base);
            if mbi.Type == MEM_PRIVATE && base >= at && a_end <= end {
                // Only non-placeholders fail `MEM_COALESCE_PLACEHOLDERS` with itself? Wait: single
                // `MEM_COALESCE_PLACEHOLDERS` of `a_end - base` checks if it's a placeholder only
                // with 2+, so test `VirtualFree(base, 0, MEM_RELEASE)` -> re-reserve placeholder is
                // always safe since nothing is committed/mapped here (`State == MEM_RESERVE` or cleared)!
                if unsafe { VirtualFree(base as *mut _, 0, MEM_RELEASE) } != 0 {
                    let _ = unsafe {
                        (fns.virtual_alloc2)(
                            null_mut(),
                            base as *const _,
                            a_end - base,
                            MEM_RESERVE | MEM_RESERVE_PLACEHOLDER,
                            PAGE_NOACCESS,
                            null_mut(),
                            0,
                        )
                    };
                }
            }
            c = a_end;
        }
        unsafe { VirtualFree(at as *mut _, span64, MEM_RELEASE | MEM_COALESCE_PLACEHOLDERS) };
    }
    Ok(())
}

/// Maps `[file_offset, file_offset + len)` of Win32 section `section` at `at` with `win_prot`.
/// Note: `at` and `file_offset` must be multiples of 64 KiB (`GRANULARITY`).
pub(crate) fn map_section_piece(
    section: *mut c_void,
    at: usize,
    file_offset: u64,
    len: usize,
    win_prot: u32,
) -> Result<(), i32> {
    if !at.is_multiple_of(GRANULARITY) || !(file_offset as usize).is_multiple_of(GRANULARITY) || len == 0 {
        return Err(libc::EINVAL);
    }
    let Some(fns) = api() else {
        return Err(libc::ENOSYS);
    };
    let span64 = len.next_multiple_of(GRANULARITY);
    let proc = unsafe { GetCurrentProcess() };

    // Fast path: `[at, at + span64)` sits in a placeholder (possibly larger). Split & map directly.
    if let Some(mbi) = query_mbi(at)
        && mbi.State == MEM_RESERVE
        && mbi.Type == MEM_PRIVATE
    {
        let alloc_base = mbi.AllocationBase as usize;
        let reg_end = (mbi.BaseAddress as usize).saturating_add(mbi.RegionSize);
        if (alloc_base < at || reg_end > at + span64) && reg_end >= at + span64 {
            unsafe {
                VirtualFree(
                    at as *mut _,
                    span64,
                    MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER,
                )
            };
        }
        let view = unsafe {
            (fns.map_view_of_file3)(
                section,
                proc as *mut _,
                at as *const _,
                file_offset,
                len,
                MEM_REPLACE_PLACEHOLDER,
                win_prot,
                null_mut(),
                0,
            )
        };
        if !view.is_null() {
            return Ok(());
        }
    }

    // Slow path: normalize placeholders/decommitted blocks/existing views inside `[at, at + span64)`.
    ensure_placeholder(fns, at, span64)?;
    let view = unsafe {
        (fns.map_view_of_file3)(
            section,
            proc as *mut _,
            at as *const _,
            file_offset,
            len,
            MEM_REPLACE_PLACEHOLDER,
            win_prot,
            null_mut(),
            0,
        )
    };
    if !view.is_null() {
        return Ok(());
    }
    // If `[at, at + span64)` was a single non-placeholder private MEM_RESERVE (e.g. previously
    // committed & decommitted), convert it and retry once.
    if let Some(mbi) = query_mbi(at)
        && mbi.Type == MEM_PRIVATE
        && mbi.State == MEM_RESERVE
    {
        let base = mbi.AllocationBase as usize;
        let a_end = allocation_end(base);
        if base == at && a_end == at + span64 && unsafe { VirtualFree(base as *mut _, 0, MEM_RELEASE) } != 0 {
            let reserved = unsafe {
                (fns.virtual_alloc2)(
                    null_mut(),
                    base as *const _,
                    span64,
                    MEM_RESERVE | MEM_RESERVE_PLACEHOLDER,
                    PAGE_NOACCESS,
                    null_mut(),
                    0,
                )
            };
            if !reserved.is_null() {
                let view2 = unsafe {
                    (fns.map_view_of_file3)(
                        section,
                        proc as *mut _,
                        at as *const _,
                        file_offset,
                        len,
                        MEM_REPLACE_PLACEHOLDER,
                        win_prot,
                        null_mut(),
                        0,
                    )
                };
                if !view2.is_null() {
                    return Ok(());
                }
            }
        }
    }
    let err = unsafe { GetLastError() };
    Err(if err == 0 { libc::ENOMEM } else { err as i32 })
}

/// An anonymous Windows pagefile-backed memory section with a permanent CPU mapping for host/feed
/// inspection (`Shown`) and shareable section handle for `MapViewOfFile3` alias views (`Table`).
pub struct WinSection {
    handle: *mut c_void,
    view: *mut u8,
    bytes: usize,
}

// SAFETY: A Win32 section HANDLE and its permanent process-wide RW view remain valid across threads
// for the lifetime of `WinSection` (dropped only after all `Arc<WinSection>` owners drop).
unsafe impl Send for WinSection {}
unsafe impl Sync for WinSection {}

impl Drop for WinSection {
    fn drop(&mut self) {
        unsafe {
            if !self.view.is_null() {
                UnmapViewOfFile(self.view.cast());
            }
            if !self.handle.is_null() {
                CloseHandle(self.handle);
            }
        }
    }
}

impl WinSection {
    pub fn new(bytes: usize) -> Result<Arc<Self>, i32> {
        if bytes == 0 {
            return Err(libc::EINVAL);
        }
        let size = bytes as u64;
        // SAFETY: creating an anonymous pagefile-backed section object of `bytes` bytes.
        let handle = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                null(),
                PAGE_READWRITE,
                (size >> 32) as u32,
                size as u32,
                null(),
            )
        };
        if handle.is_null() {
            return Err(unsafe { GetLastError() } as i32);
        }
        // SAFETY: mapping the entire section RW for persistent host read/write access.
        let view = unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, bytes) }.cast::<u8>();
        if view.is_null() {
            let err = unsafe { GetLastError() } as i32;
            unsafe { CloseHandle(handle) };
            return Err(err);
        }
        Ok(Arc::new(Self { handle, view, bytes }))
    }

    pub fn handle_isize(&self) -> isize {
        self.handle as isize
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn ptr_at(&self, offset: usize) -> *const u8 {
        debug_assert!(offset <= self.bytes);
        // SAFETY: `offset <= self.bytes` within the mapped view.
        unsafe { self.view.add(offset) }
    }

    pub fn read(&self, offset: usize, out: &mut [u8]) -> bool {
        let Some(end) = offset.checked_add(out.len()) else {
            return false;
        };
        if end > self.bytes {
            return false;
        }
        // SAFETY: `offset..end` is in bounds of `self.view` and non-overlapping with `out`.
        unsafe { std::ptr::copy_nonoverlapping(self.view.add(offset), out.as_mut_ptr(), out.len()) };
        true
    }

    pub fn read_atomic(&self, offset: usize, out: &mut [u8]) -> bool {
        let Some(end) = offset.checked_add(out.len()) else {
            return false;
        };
        if end > self.bytes {
            return false;
        }
        // SAFETY: aligned 8-byte atomic loads sample while another view of the section may write.
        let src_addr = self.view as usize + offset;
        if src_addr.is_multiple_of(8) && out.len().is_multiple_of(8) {
            let src = src_addr as *const AtomicU64;
            for (i, dst) in out.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                let word = unsafe { (*src.add(i)).load(Ordering::Relaxed) };
                dst.copy_from_slice(&word.to_ne_bytes());
            }
            return true;
        }
        unsafe { std::ptr::copy_nonoverlapping(self.view.add(offset), out.as_mut_ptr(), out.len()) };
        true
    }

    pub fn write(&self, offset: usize, src: &[u8]) -> bool {
        let Some(end) = offset.checked_add(src.len()) else {
            return false;
        };
        if end > self.bytes {
            return false;
        }
        // SAFETY: `offset..end` is in bounds of `self.view`.
        unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), self.view.add(offset), src.len()) };
        true
    }
}
