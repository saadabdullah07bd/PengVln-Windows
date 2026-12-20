#![cfg(windows)]
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Once, mpsc};

use crate::window::{MONITORINFO, RECT};
use crate::x11::Pointer;

type Hwnd = isize;
type WndProc = unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize;
type MonitorEnumProc = unsafe extern "system" fn(isize, isize, *const RECT, isize) -> i32;

const CS_OWNDC: u32 = 0x0020;
const WS_OVERLAPPED: u32 = 0x0000_0000;
const WS_POPUP: u32 = 0x8000_0000;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_MINIMIZEBOX: u32 = 0x0002_0000;
const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
const WS_OVERLAPPEDWINDOW: u32 =
    WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;

const SW_SHOW: i32 = 5;
const GWL_STYLE: i32 = -16;

const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_FRAMECHANGED: u32 = 0x0020;
const HWND_TOP: isize = 0;

const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;
const MAPVK_VK_TO_CHAR: u32 = 2;

const WM_DESTROY: u32 = 0x0002;
const WM_SIZE: u32 = 0x0005;
const WM_SETFOCUS: u32 = 0x0007;
const WM_KILLFOCUS: u32 = 0x0008;
const WM_CLOSE: u32 = 0x0010;
const WM_SETCURSOR: u32 = 0x0020;
const WM_INPUT: u32 = 0x00FF;
const WM_SYSKEYDOWN: u32 = 0x0104;
const WM_MOUSEWHEEL: u32 = 0x020A;
const WM_APP: u32 = 0x8000;

const WM_APP_SHOW: u32 = WM_APP + 1;
const WM_APP_SET_FULLSCREEN: u32 = WM_APP + 2;
const WM_APP_HIDE_CURSOR: u32 = WM_APP + 3;
const WM_APP_LOCK_POINTER: u32 = WM_APP + 4;
const WM_APP_CONFINE_POINTER: u32 = WM_APP + 5;
const WM_APP_WARP_POINTER: u32 = WM_APP + 6;

const HTCLIENT: isize = 1;
const VK_RETURN: usize = 0x0D;
const VK_LBUTTON: i32 = 0x01;
const VK_RBUTTON: i32 = 0x02;
const VK_MBUTTON: i32 = 0x04;
const VK_XBUTTON1: i32 = 0x05;
const VK_XBUTTON2: i32 = 0x06;

const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
const MONITOR_DEFAULTTONEAREST: u32 = 2;
const RIM_INPUT: usize = 0;
const RID_INPUT: u32 = 0x1000_0003;
const RIM_TYPEMOUSE: u32 = 0;
const MOUSE_MOVE_ABSOLUTE: u16 = 0x0001;
const RIDEV_INPUTSINK: u32 = 0x0000_0100;

const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;
const ES_CONTINUOUS: u32 = 0x8000_0000;

const IDC_ARROW: usize = 32512;

#[repr(C)]
struct WndClassExW {
    cbSize: u32,
    style: u32,
    lpfnWndProc: WndProc,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: isize,
    hIcon: isize,
    hCursor: isize,
    hbrBackground: isize,
    lpszMenuName: *const u16,
    lpszClassName: *const u16,
    hIconSm: isize,
}

#[repr(C)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    wParam: usize,
    lParam: isize,
    time: u32,
    pt: [i32; 2],
}

#[repr(C)]
struct RawInputDevice {
    usUsagePage: u16,
    usUsage: u16,
    dwFlags: u32,
    hwndTarget: Hwnd,
}

#[repr(C)]
struct RawInputHeader {
    dwType: u32,
    dwSize: u32,
    hDevice: isize,
    wParam: usize,
}

#[repr(C)]
struct RawMouse {
    usFlags: u16,
    _pad: u16,
    ulButtons: u32,
    ulRawButtons: u32,
    lLastX: i32,
    lLastY: i32,
    ulExtraInformation: u32,
}

#[repr(C)]
struct RawInputMouse {
    header: RawInputHeader,
    mouse: RawMouse,
}

#[repr(C)]
struct MonitorInfoExW {
    info: MONITORINFO,
    szDevice: [u16; 32],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> isize;
    fn GetProcAddress(module: isize, name: *const u8) -> *const c_void;
    fn SetThreadExecutionState(esFlags: u32) -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassExW(wc: *const WndClassExW) -> u16;
    fn CreateWindowExW(
        dwExStyle: u32,
        lpClassName: *const u16,
        lpWindowName: *const u16,
        dwStyle: u32,
        x: i32,
        y: i32,
        nWidth: i32,
        nHeight: i32,
        hWndParent: Hwnd,
        hMenu: isize,
        hInstance: isize,
        lpParam: *const c_void,
    ) -> Hwnd;
    fn DestroyWindow(hwnd: Hwnd) -> i32;
    fn ShowWindow(hwnd: Hwnd, nCmdShow: i32) -> i32;
    fn SetForegroundWindow(hwnd: Hwnd) -> i32;
    fn DefWindowProcW(hwnd: Hwnd, msg: u32, wParam: usize, lParam: isize) -> isize;
    fn PostMessageW(hwnd: Hwnd, msg: u32, wParam: usize, lParam: isize) -> i32;
    fn PostQuitMessage(nExitCode: i32);
    fn GetMessageW(lpMsg: *mut Msg, hWnd: Hwnd, wMsgFilterMin: u32, wMsgFilterMax: u32) -> i32;
    fn TranslateMessage(lpMsg: *const Msg) -> i32;
    fn DispatchMessageW(lpMsg: *const Msg) -> isize;
    fn GetSystemMetrics(nIndex: i32) -> i32;
    fn GetClientRect(hwnd: Hwnd, lpRect: *mut RECT) -> i32;
    fn ClientToScreen(hwnd: Hwnd, lpPoint: *mut [i32; 2]) -> i32;
    fn ScreenToClient(hwnd: Hwnd, lpPoint: *mut [i32; 2]) -> i32;
    fn GetCursorPos(lpPoint: *mut [i32; 2]) -> i32;
    fn SetCursorPos(x: i32, y: i32) -> i32;
    fn ClipCursor(lpRect: *const RECT) -> i32;
    fn ShowCursor(bShow: i32) -> i32;
    fn GetForegroundWindow() -> Hwnd;
    fn GetAsyncKeyState(vKey: i32) -> i16;
    fn MapVirtualKeyW(uCode: u32, uMapType: u32) -> u32;
    fn AdjustWindowRectEx(lpRect: *mut RECT, dwStyle: u32, bMenu: i32, dwExStyle: u32) -> i32;
    fn SetWindowLongPtrW(hwnd: Hwnd, nIndex: i32, dwNewLong: isize) -> isize;
    fn SetWindowPos(
        hwnd: Hwnd,
        hwndInsertAfter: Hwnd,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        uFlags: u32,
    ) -> i32;
    fn GetWindowPlacement(hwnd: Hwnd, lpwndpl: *mut WindowPlacement) -> i32;
    fn SetWindowPlacement(hwnd: Hwnd, lpwndpl: *const WindowPlacement) -> i32;
    fn MonitorFromWindow(hwnd: Hwnd, dwFlags: u32) -> isize;
    fn GetMonitorInfoW(hMonitor: isize, lpmi: *mut MONITORINFO) -> i32;
    fn EnumDisplayMonitors(
        hdc: isize,
        lprcClip: *const RECT,
        lpfnEnum: MonitorEnumProc,
        dwData: isize,
    ) -> i32;
    fn LoadCursorW(hInstance: isize, lpCursorName: *const u16) -> isize;
    fn LoadIconW(hInstance: isize, lpIconName: *const u16) -> isize;
    fn CreateIcon(
        hInstance: isize,
        nWidth: i32,
        nHeight: i32,
        cPlanes: u8,
        cBitsPixel: u8,
        lpbANDbits: *const u8,
        lpbXORbits: *const u8,
    ) -> isize;
    fn RegisterRawInputDevices(pRawInputDevices: *const RawInputDevice, uiNumDevices: u32, cbSize: u32) -> i32;
    fn GetRawInputData(
        hRawInput: isize,
        uiCommand: u32,
        pData: *mut c_void,
        pcbSize: *mut u32,
        cbSizeHeader: u32,
    ) -> u32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetStockObject(i: i32) -> isize;
}

const BLACK_BRUSH: i32 = 4;

#[repr(C)]
#[derive(Clone, Copy)]
struct WindowPlacement {
    length: u32,
    flags: u32,
    showCmd: u32,
    ptMinPosition: [i32; 2],
    ptMaxPosition: [i32; 2],
    rcNormalPosition: RECT,
}

impl Default for WindowPlacement {
    fn default() -> Self {
        Self {
            length: size_of::<Self>() as u32,
            flags: 0,
            showCmd: 1,
            ptMinPosition: [0; 2],
            ptMaxPosition: [0; 2],
            rcNormalPosition: RECT {
                left: 100,
                top: 100,
                right: 1380,
                bottom: 820,
            },
        }
    }
}

struct WindowThreadState {
    hwnd: Hwnd,
    fullscreen: bool,
    cursor_hidden: bool,
    cursor_shown_state: bool,
    pointer_locked: bool,
    pointer_confined: bool,
    saved_placement: WindowPlacement,
}

static MAIN_HWND: AtomicUsize = AtomicUsize::new(0);
static CLIENT_W: AtomicU32 = AtomicU32::new(0);
static CLIENT_H: AtomicU32 = AtomicU32::new(0);
static FOCUSED: AtomicBool = AtomicBool::new(false);
static FULLSCREEN_STATE: AtomicBool = AtomicBool::new(false);
static WHEEL_NOTCHES: AtomicI32 = AtomicI32::new(0);
static RAW_DX: AtomicI32 = AtomicI32::new(0);
static RAW_DY: AtomicI32 = AtomicI32::new(0);

thread_local! {
    static WIN_STATE: std::cell::RefCell<Option<WindowThreadState>> = const { std::cell::RefCell::new(None) };
}

fn enable_dpi_awareness() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let user32 = wide_str("user32.dll");
        // SAFETY: user32.dll is loaded in every GUI process; GetProcAddress checks availability.
        unsafe {
            let hmod = GetModuleHandleW(user32.as_ptr());
            if hmod != 0 {
                let p = GetProcAddress(hmod, c"SetProcessDpiAwarenessContext".as_ptr().cast());
                if !p.is_null() {
                    let set_ctx: unsafe extern "system" fn(isize) -> i32 = std::mem::transmute(p);
                    // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
                    if set_ctx(-4) != 0 {
                        return;
                    }
                }
                let p2 = GetProcAddress(hmod, c"SetProcessDPIAware".as_ptr().cast());
                if !p2.is_null() {
                    let set_aware: unsafe extern "system" fn() -> i32 = std::mem::transmute(p2);
                    let _ = set_aware();
                }
            }
        }
    });
}

fn wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn build_app_icon(hinstance: isize) -> isize {
    const TITLE_ICON: &[u8] = include_bytes!("../../pengvin-gui/assets/title-256.png");
    if let Ok(img) = image::load_from_memory_with_format(TITLE_ICON, image::ImageFormat::Png) {
        let rgba = img.resize(64, 64, image::imageops::FilterType::Lanczos3).into_rgba8();
        let (w, h) = rgba.dimensions();
        let mut bgra = Vec::with_capacity((w * h * 4) as usize);
        let mask_stride = ((w as usize + 31) / 32) * 4;
        let and_mask = vec![0u8; mask_stride * h as usize];
        for p in rgba.pixels() {
            let [r, g, b, a] = p.0;
            bgra.extend_from_slice(&[b, g, r, a]);
        }
        let icon = unsafe {
            CreateIcon(
                hinstance,
                w as i32,
                h as i32,
                1,
                32,
                and_mask.as_ptr(),
                bgra.as_ptr(),
            )
        };
        if icon != 0 {
            return icon;
        }
    }
    unsafe { LoadIconW(hinstance, 1usize as *const u16) }
}

fn target_monitor_rect(hint_hwnd: Hwnd) -> RECT {
    let wanted = crate::window::fullscreen_output();
    let mut found: Option<(RECT, bool)> = None;
    let mut list: Vec<(RECT, bool, String)> = Vec::new();
    unsafe extern "system" fn enum_cb(hmon: isize, _hdc: isize, _rc: *const RECT, data: isize) -> i32 {
        let list = unsafe { &mut *(data as *mut Vec<(RECT, bool, String)>) };
        let mut mi = MonitorInfoExW {
            info: MONITORINFO {
                cbSize: size_of::<MonitorInfoExW>() as u32,
                rcMonitor: RECT::default(),
                rcWork: RECT::default(),
                dwFlags: 0,
            },
            szDevice: [0; 32],
        };
        if unsafe { GetMonitorInfoW(hmon, &raw mut mi.info) } != 0 {
            let end = mi.szDevice.iter().position(|&c| c == 0).unwrap_or(mi.szDevice.len());
            let name = String::from_utf16_lossy(&mi.szDevice[..end]);
            list.push((mi.info.rcMonitor, (mi.info.dwFlags & 1) != 0, name));
        }
        1
    }
    unsafe { EnumDisplayMonitors(0, std::ptr::null(), enum_cb, (&raw mut list) as isize) };

    if let Some(ref want) = wanted {
        if let Some((rc, prim, _)) = list.iter().find(|(_, _, name)| {
            name.eq_ignore_ascii_case(want)
                || name.trim_start_matches(r"\\.\").eq_ignore_ascii_case(want)
        }) {
            found = Some((*rc, *prim));
        }
    }
    if found.is_none() && hint_hwnd != 0 {
        let hmon = unsafe { MonitorFromWindow(hint_hwnd, MONITOR_DEFAULTTONEAREST) };
        if hmon != 0 {
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                rcMonitor: RECT::default(),
                rcWork: RECT::default(),
                dwFlags: 0,
            };
            if unsafe { GetMonitorInfoW(hmon, &raw mut mi) } != 0 {
                found = Some((mi.rcMonitor, (mi.dwFlags & 1) != 0));
            }
        }
    }
    if let Some((rc, _)) = found {
        return rc;
    }
    if let Some((rc, _, _)) = list.iter().find(|(_, prim, _)| *prim).or_else(|| list.first()) {
        return *rc;
    }
    RECT {
        left: 0,
        top: 0,
        right: unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1920),
        bottom: unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(1080),
    }
}

fn update_cursor_visibility(st: &mut WindowThreadState) {
    let want_hidden = (st.cursor_hidden || st.pointer_locked) && FOCUSED.load(Ordering::Relaxed);
    let want_shown = !want_hidden;
    if st.cursor_shown_state != want_shown {
        st.cursor_shown_state = want_shown;
        unsafe { ShowCursor(i32::from(want_shown)) };
    }
    if (st.pointer_locked || st.pointer_confined) && FOCUSED.load(Ordering::Relaxed) {
        let mut rc = RECT::default();
        if unsafe { GetClientRect(st.hwnd, &raw mut rc) } != 0 {
            let mut tl = [rc.left, rc.top];
            let mut br = [rc.right, rc.bottom];
            unsafe {
                ClientToScreen(st.hwnd, &raw mut tl);
                ClientToScreen(st.hwnd, &raw mut br);
            }
            let clip = if st.pointer_locked {
                let cx = (tl[0] + br[0]) / 2;
                let cy = (tl[1] + br[1]) / 2;
                RECT {
                    left: cx,
                    top: cy,
                    right: cx + 1,
                    bottom: cy + 1,
                }
            } else {
                RECT {
                    left: tl[0],
                    top: tl[1],
                    right: br[0],
                    bottom: br[1],
                }
            };
            unsafe { ClipCursor(&raw const clip) };
        }
    } else {
        unsafe { ClipCursor(std::ptr::null()) };
    }
}

fn apply_fullscreen(st: &mut WindowThreadState, fullscreen: bool) {
    if st.fullscreen == fullscreen {
        return;
    }
    st.fullscreen = fullscreen;
    FULLSCREEN_STATE.store(fullscreen, Ordering::Relaxed);
    unsafe {
        if fullscreen {
            let _ = GetWindowPlacement(st.hwnd, &raw mut st.saved_placement);
            let mon = target_monitor_rect(st.hwnd);
            SetWindowLongPtrW(st.hwnd, GWL_STYLE, WS_POPUP as isize);
            SetWindowPos(
                st.hwnd,
                HWND_TOP,
                mon.left,
                mon.top,
                mon.right - mon.left,
                mon.bottom - mon.top,
                SWP_FRAMECHANGED | SWP_NOZORDER,
            );
        } else {
            SetWindowLongPtrW(st.hwnd, GWL_STYLE, WS_OVERLAPPEDWINDOW as isize);
            let _ = SetWindowPlacement(st.hwnd, &raw const st.saved_placement);
            SetWindowPos(
                st.hwnd,
                0,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
        }
    }
}

unsafe extern "system" fn wnd_proc(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize {
    match msg {
        WM_SIZE => {
            let w = (lparam as usize & 0xFFFF) as u32;
            let h = ((lparam as usize >> 16) & 0xFFFF) as u32;
            if w > 0 && h > 0 {
                CLIENT_W.store(w, Ordering::Relaxed);
                CLIENT_H.store(h, Ordering::Relaxed);
            }
            0
        }
        WM_SETFOCUS => {
            FOCUSED.store(true, Ordering::Relaxed);
            unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED) };
            WIN_STATE.with(|cell| {
                if let Some(ref mut st) = *cell.borrow_mut() {
                    update_cursor_visibility(st);
                }
            });
            0
        }
        WM_KILLFOCUS => {
            FOCUSED.store(false, Ordering::Relaxed);
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
            WIN_STATE.with(|cell| {
                if let Some(ref mut st) = *cell.borrow_mut() {
                    update_cursor_visibility(st);
                }
            });
            0
        }
        WM_SETCURSOR => {
            let hit = (lparam as usize & 0xFFFF) as isize;
            if hit == HTCLIENT {
                let hidden = WIN_STATE.with(|cell| {
                    cell.borrow()
                        .as_ref()
                        .is_some_and(|st| st.cursor_hidden || st.pointer_locked)
                });
                if hidden && FOCUSED.load(Ordering::Relaxed) {
                    return 1;
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as u16) as i16;
            let notches = i32::from(delta) / 120;
            if notches != 0 {
                WHEEL_NOTCHES.fetch_add(notches, Ordering::Relaxed);
            }
            0
        }
        WM_INPUT => {
            if wparam == RIM_INPUT {
                let mut raw: RawInputMouse = unsafe { std::mem::zeroed() };
                let mut size = size_of::<RawInputMouse>() as u32;
                let got = unsafe {
                    GetRawInputData(
                        lparam,
                        RID_INPUT,
                        (&raw mut raw).cast(),
                        &raw mut size,
                        size_of::<RawInputHeader>() as u32,
                    )
                };
                if got != u32::MAX
                    && raw.header.dwType == RIM_TYPEMOUSE
                    && (raw.mouse.usFlags & MOUSE_MOVE_ABSOLUTE) == 0
                {
                    if raw.mouse.lLastX != 0 {
                        RAW_DX.fetch_add(raw.mouse.lLastX, Ordering::Relaxed);
                    }
                    if raw.mouse.lLastY != 0 {
                        RAW_DY.fetch_add(raw.mouse.lLastY, Ordering::Relaxed);
                    }
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SYSKEYDOWN => {
            // Alt+Enter toggles fullscreen natively.
            if wparam == VK_RETURN && (lparam & (1 << 29)) != 0 && (lparam & (1 << 30)) == 0 {
                WIN_STATE.with(|cell| {
                    if let Some(ref mut st) = *cell.borrow_mut() {
                        let next = !st.fullscreen;
                        apply_fullscreen(st, next);
                        tracing::info!(fullscreen = next, "native Win32 window toggled fullscreen");
                    }
                });
                return 0;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_APP_SHOW => {
            unsafe {
                ShowWindow(hwnd, SW_SHOW);
                SetForegroundWindow(hwnd);
            }
            0
        }
        WM_APP_SET_FULLSCREEN => {
            WIN_STATE.with(|cell| {
                if let Some(ref mut st) = *cell.borrow_mut() {
                    apply_fullscreen(st, wparam != 0);
                }
            });
            0
        }
        WM_APP_HIDE_CURSOR => {
            WIN_STATE.with(|cell| {
                if let Some(ref mut st) = *cell.borrow_mut() {
                    st.cursor_hidden = wparam != 0;
                    update_cursor_visibility(st);
                }
            });
            0
        }
        WM_APP_LOCK_POINTER => {
            WIN_STATE.with(|cell| {
                if let Some(ref mut st) = *cell.borrow_mut() {
                    st.pointer_locked = wparam != 0;
                    update_cursor_visibility(st);
                }
            });
            0
        }
        WM_APP_CONFINE_POINTER => {
            WIN_STATE.with(|cell| {
                if let Some(ref mut st) = *cell.borrow_mut() {
                    st.pointer_confined = wparam != 0;
                    update_cursor_visibility(st);
                }
            });
            0
        }
        WM_APP_WARP_POINTER => {
            let mut pt = [wparam as i32, lparam as i32];
            unsafe {
                ClientToScreen(hwnd, &raw mut pt);
                SetCursorPos(pt[0], pt[1]);
            }
            0
        }
        WM_CLOSE => {
            crate::psm::end_title("window closed");
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            unsafe {
                ClipCursor(std::ptr::null());
                SetThreadExecutionState(ES_CONTINUOUS);
                PostQuitMessage(0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub struct Display {
    hinstance: isize,
}

impl Display {
    pub fn open() -> Result<Self, String> {
        enable_dpi_awareness();
        let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
        if hinstance == 0 {
            return Err("GetModuleHandleW failed".into());
        }
        Ok(Self { hinstance })
    }

    pub fn hinstance(&self) -> *mut c_void {
        self.hinstance as *mut c_void
    }

    pub fn screen_size(&self) -> (u16, u16) {
        let rc = target_monitor_rect(MAIN_HWND.load(Ordering::Relaxed) as Hwnd);
        let w = (rc.right - rc.left).clamp(1, i32::from(u16::MAX)) as u16;
        let h = (rc.bottom - rc.top).clamp(1, i32::from(u16::MAX)) as u16;
        (w, h)
    }

    pub fn with_bare_window<R>(&self, f: impl FnOnce(usize) -> R) -> Result<R, String> {
        let cls = wide_str("STATIC");
        let title = wide_str("PengVIn Probe");
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                cls.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                16,
                16,
                0,
                0,
                self.hinstance,
                std::ptr::null(),
            )
        };
        if hwnd == 0 {
            return Err(format!(
                "CreateWindowExW(probe) failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let out = f(hwnd as usize);
        unsafe { DestroyWindow(hwnd) };
        Ok(out)
    }

    pub fn create_window(
        &self,
        width: u16,
        height: u16,
        title: &str,
        fullscreen: bool,
    ) -> Result<usize, String> {
        let hinstance = self.hinstance;
        let title_owned = title.to_owned();
        let (tx, rx) = mpsc::sync_channel::<Result<usize, String>>(1);

        std::thread::Builder::new()
            .name("win32 window".into())
            .spawn(move || {
                let class_name = wide_str("PengVInTitleWindow");
                tracing::debug!("win32_window: building icon");
                let icon = build_app_icon(hinstance);
                tracing::debug!(icon, "win32_window: icon built, registering class");
                let cursor = unsafe { LoadCursorW(0, IDC_ARROW as *const u16) };
                let bg = unsafe { GetStockObject(BLACK_BRUSH) };
                let wc = WndClassExW {
                    cbSize: size_of::<WndClassExW>() as u32,
                    style: CS_OWNDC,
                    lpfnWndProc: wnd_proc,
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: hinstance,
                    hIcon: icon,
                    hCursor: cursor,
                    hbrBackground: bg,
                    lpszMenuName: std::ptr::null(),
                    lpszClassName: class_name.as_ptr(),
                    hIconSm: icon,
                };
                if unsafe { RegisterClassExW(&raw const wc) } == 0 {
                    let err = std::io::Error::last_os_error();
                    // ERROR_CLASS_ALREADY_EXISTS = 1410
                    if err.raw_os_error() != Some(1410) {
                        let _ = tx.send(Err(format!("RegisterClassExW failed: {err}")));
                        return;
                    }
                }
                tracing::debug!("win32_window: class registered, resolving monitor rect");

                let mon = target_monitor_rect(0);
                let (style, x, y, outer_w, outer_h, init_cw, init_ch) = if fullscreen {
                    let mw = (mon.right - mon.left).max(1);
                    let mh = (mon.bottom - mon.top).max(1);
                    (WS_POPUP, mon.left, mon.top, mw, mh, mw as u32, mh as u32)
                } else {
                    let mut r = RECT {
                        left: 0,
                        top: 0,
                        right: i32::from(width),
                        bottom: i32::from(height),
                    };
                    unsafe { AdjustWindowRectEx(&raw mut r, WS_OVERLAPPEDWINDOW, 0, 0) };
                    let ow = r.right - r.left;
                    let oh = r.bottom - r.top;
                    let cx = mon.left + ((mon.right - mon.left - ow) / 2).max(0);
                    let cy = mon.top + ((mon.bottom - mon.top - oh) / 2).max(0);
                    (
                        WS_OVERLAPPEDWINDOW,
                        cx,
                        cy,
                        ow,
                        oh,
                        u32::from(width),
                        u32::from(height),
                    )
                };

                let wtitle = wide_str(&title_owned);
                tracing::debug!(outer_w, outer_h, x, y, fullscreen, "win32_window: calling CreateWindowExW");
                let hwnd = unsafe {
                    CreateWindowExW(
                        0,
                        class_name.as_ptr(),
                        wtitle.as_ptr(),
                        style,
                        x,
                        y,
                        outer_w,
                        outer_h,
                        0,
                        0,
                        hinstance,
                        std::ptr::null(),
                    )
                };
                tracing::debug!(hwnd, "win32_window: CreateWindowExW returned");
                if hwnd == 0 {
                    let _ = tx.send(Err(format!(
                        "CreateWindowExW failed: {}",
                        std::io::Error::last_os_error()
                    )));
                    return;
                }

                MAIN_HWND.store(hwnd as usize, Ordering::Relaxed);
                CLIENT_W.store(init_cw, Ordering::Relaxed);
                CLIENT_H.store(init_ch, Ordering::Relaxed);
                FULLSCREEN_STATE.store(fullscreen, Ordering::Relaxed);

                let rid = RawInputDevice {
                    usUsagePage: 0x01,
                    usUsage: 0x02,
                    dwFlags: RIDEV_INPUTSINK,
                    hwndTarget: hwnd,
                };
                unsafe {
                    RegisterRawInputDevices(&raw const rid, 1, size_of::<RawInputDevice>() as u32);
                }

                let mut placement = WindowPlacement::default();
                if fullscreen {
                    let mut r = RECT {
                        left: 0,
                        top: 0,
                        right: i32::from(width).max(1280),
                        bottom: i32::from(height).max(720),
                    };
                    unsafe { AdjustWindowRectEx(&raw mut r, WS_OVERLAPPEDWINDOW, 0, 0) };
                    let ow = r.right - r.left;
                    let oh = r.bottom - r.top;
                    let wx = mon.left + ((mon.right - mon.left - ow) / 2).max(0);
                    let wy = mon.top + ((mon.bottom - mon.top - oh) / 2).max(0);
                    placement.rcNormalPosition = RECT {
                        left: wx,
                        top: wy,
                        right: wx + ow,
                        bottom: wy + oh,
                    };
                } else {
                    unsafe { GetWindowPlacement(hwnd, &raw mut placement) };
                }

                WIN_STATE.with(|cell| {
                    *cell.borrow_mut() = Some(WindowThreadState {
                        hwnd,
                        fullscreen,
                        cursor_hidden: false,
                        cursor_shown_state: true,
                        pointer_locked: false,
                        pointer_confined: false,
                        saved_placement: placement,
                    });
                });

                let _ = tx.send(Ok(hwnd as usize));

                let mut msg: Msg = unsafe { std::mem::zeroed() };
                loop {
                    let ret = unsafe { GetMessageW(&raw mut msg, 0, 0, 0) };
                    if ret <= 0 {
                        break;
                    }
                    unsafe {
                        TranslateMessage(&raw const msg);
                        DispatchMessageW(&raw const msg);
                    }
                }
            })
            .map_err(|e| format!("failed to spawn Win32 window thread: {e}"))?;

        rx.recv()
            .map_err(|_| "Win32 window thread exited before creating window".to_string())?
    }

    pub fn map(&self, hwnd: usize) {
        if hwnd != 0 {
            unsafe { PostMessageW(hwnd as Hwnd, WM_APP_SHOW, 0, 0) };
        }
    }

    pub fn set_fullscreen(&self, hwnd: usize, fullscreen: bool) {
        if hwnd != 0 {
            unsafe { PostMessageW(hwnd as Hwnd, WM_APP_SET_FULLSCREEN, usize::from(fullscreen), 0) };
        }
    }

    pub fn client_size(&self) -> Option<(u32, u32)> {
        let w = CLIENT_W.load(Ordering::Relaxed);
        let h = CLIENT_H.load(Ordering::Relaxed);
        (w > 0 && h > 0).then_some((w, h))
    }

    pub fn size_line(&self) -> String {
        let (w, h) = self.client_size().unwrap_or((0, 0));
        let (sw, sh) = self.screen_size();
        format!("win32={w}x{h} screen={sw}x{sh} fullscreen={}", FULLSCREEN_STATE.load(Ordering::Relaxed))
    }

    pub fn focused(&self, hwnd: usize) -> bool {
        if hwnd == 0 {
            return false;
        }
        unsafe { GetForegroundWindow() == hwnd as Hwnd }
    }

    pub fn key_down(&self, vk: u8) -> bool {
        let hwnd = MAIN_HWND.load(Ordering::Relaxed) as Hwnd;
        if hwnd != 0 && unsafe { GetForegroundWindow() } != hwnd {
            return false;
        }
        (unsafe { GetAsyncKeyState(i32::from(vk)) } as u16 & 0x8000) != 0
    }

    pub fn keys_down(&self) -> Vec<u8> {
        let hwnd = MAIN_HWND.load(Ordering::Relaxed) as Hwnd;
        if hwnd != 0 && unsafe { GetForegroundWindow() } != hwnd {
            return Vec::new();
        }
        let mut out = Vec::new();
        for vk in 1u8..=254 {
            if (unsafe { GetAsyncKeyState(i32::from(vk)) } as u16 & 0x8000) != 0 {
                out.push(vk);
            }
        }
        out
    }

    pub fn key_character(&self, vk: u8) -> Option<u32> {
        let ch = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_CHAR) } & 0xFFFF;
        (ch != 0).then_some(ch)
    }

    pub fn pointer(&self, hwnd: usize) -> Option<Pointer> {
        if hwnd == 0 {
            return None;
        }
        let mut pt = [0i32; 2];
        if unsafe { GetCursorPos(&raw mut pt) } == 0 {
            return None;
        }
        if unsafe { ScreenToClient(hwnd as Hwnd, &raw mut pt) } == 0 {
            return None;
        }
        let mut rc = RECT::default();
        if unsafe { GetClientRect(hwnd as Hwnd, &raw mut rc) } == 0 {
            return None;
        }
        let w = (rc.right - rc.left).max(1);
        let h = (rc.bottom - rc.top).max(1);
        let down = |vk: i32| (unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000) != 0;
        let same_screen = pt[0] >= 0 && pt[0] < w && pt[1] >= 0 && pt[1] < h;
        Some(Pointer {
            x: pt[0],
            y: pt[1],
            width: w,
            height: h,
            buttons: [down(VK_LBUTTON), down(VK_MBUTTON), down(VK_RBUTTON)],
            side: [down(VK_XBUTTON1), down(VK_XBUTTON2)],
            same_screen,
        })
    }

    pub fn take_wheel(&self) -> i32 {
        WHEEL_NOTCHES.swap(0, Ordering::Relaxed)
    }

    pub fn take_pointer_delta(&self) -> (i32, i32) {
        (
            RAW_DX.swap(0, Ordering::Relaxed),
            RAW_DY.swap(0, Ordering::Relaxed),
        )
    }

    pub fn warp_pointer(&self, hwnd: usize, x: i32, y: i32) {
        if hwnd != 0 {
            unsafe { PostMessageW(hwnd as Hwnd, WM_APP_WARP_POINTER, x as usize, y as isize) };
        }
    }

    pub fn hide_cursor(&self, hwnd: usize, hidden: bool) {
        if hwnd != 0 {
            unsafe { PostMessageW(hwnd as Hwnd, WM_APP_HIDE_CURSOR, usize::from(hidden), 0) };
        }
    }

    pub fn set_pointer_locked(&self, hwnd: usize, locked: bool) {
        if hwnd != 0 {
            unsafe { PostMessageW(hwnd as Hwnd, WM_APP_LOCK_POINTER, usize::from(locked), 0) };
        }
    }

    pub fn set_pointer_confined(&self, hwnd: usize, confined: bool) {
        if hwnd != 0 {
            unsafe { PostMessageW(hwnd as Hwnd, WM_APP_CONFINE_POINTER, usize::from(confined), 0) };
        }
    }

    pub fn client_to_screen(&self, hwnd: usize, x: i32, y: i32) -> Option<(i32, i32)> {
        let mut pt = [x, y];
        (unsafe { ClientToScreen(hwnd as Hwnd, &raw mut pt) } != 0).then_some((pt[0], pt[1]))
    }

    pub fn monitor_from_window(&self, hwnd: usize, flags: u32) -> usize {
        unsafe { MonitorFromWindow(hwnd as Hwnd, flags) as usize }
    }
}

pub fn get_monitor_info(monitor: usize, info: *mut MONITORINFO) -> i32 {
    unsafe { GetMonitorInfoW(monitor as isize, info) }
}
