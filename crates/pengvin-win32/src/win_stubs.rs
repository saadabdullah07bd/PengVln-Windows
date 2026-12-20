//! Windows stubs for Linux-only display/overlay modules (`x11`, `wayland`, `steam_overlay`).

pub mod steam_overlay {
    pub const HELPER: &str = "steam-overlay-sockets";

    pub fn keep_sockets_on_host() {}

    pub fn serve() -> ! {
        std::process::exit(1);
    }

    pub fn answer_recording() {}
}

pub mod x11 {
    use std::ffi::c_void;

    pub fn set_keymap_cache_enabled(_enabled: bool) {}

    pub(crate) const MOD1_MASK: u16 = 1 << 3;
    pub(crate) const KEYCODE_RETURN: u8 = 36;

    pub(crate) fn keep_display_on(_on: bool) {}

    #[derive(Clone, Copy, Debug)]
    pub struct Monitor {
        pub name: u32,
        pub primary: bool,
        pub x: i32,
        pub y: i32,
        pub width: i32,
        pub height: i32,
    }

    #[derive(Clone, Debug)]
    pub enum Event {
        Close(u32),
        KeyPress {
            window: u32,
            keycode: u8,
            state: u16,
            time: u32,
        },
        KeyRelease {
            window: u32,
            keycode: u8,
            time: u32,
        },
        Button {
            window: u32,
            button: u8,
            pressed: bool,
        },
        Focus {
            window: u32,
            focused: bool,
        },
        Error {
            code: u8,
            sequence: u16,
        },
    }

    #[derive(Clone, Copy, Debug, Default)]
    pub struct Pointer {
        pub x: i32,
        pub y: i32,
        pub width: i32,
        pub height: i32,
        pub buttons: [bool; 3],
        pub side: [bool; 2],
        pub same_screen: bool,
    }

    pub struct Display;

    impl Display {
        pub fn open() -> Result<Self, String> {
            Err("X11 is not available on Windows".to_owned())
        }
        pub fn connect() -> Result<Self, String> {
            Self::open()
        }
        pub fn connection(&self) -> *mut c_void {
            std::ptr::null_mut()
        }
        pub fn screen_size(&self) -> (u16, u16) {
            (0, 0)
        }
        pub fn with_bare_window<R>(&self, _f: impl FnOnce(u32) -> R) -> Result<R, String> {
            Err("X11 is not available on Windows".to_owned())
        }
        pub fn create_window(
            &self,
            _w: u16,
            _h: u16,
            _title: &str,
            _fullscreen: bool,
        ) -> Result<u32, String> {
            Err("X11 is not available on Windows".to_owned())
        }
        pub fn map(&self, _window: u32) {}
        pub fn request_close(&self, _window: u32) {}
        pub fn set_fullscreen(&self, _window: u32, _fullscreen: bool) {}
        pub fn size(&self, _window: u32) -> Option<(u16, u16)> {
            None
        }
        pub fn to_root(&self, _window: u32, _x: i16, _y: i16) -> Option<(i32, i32)> {
            None
        }
        pub fn monitors(&self) -> Option<Vec<Monitor>> {
            None
        }
        pub fn work_area(&self) -> Option<[i32; 4]> {
            None
        }
        pub fn key_character(&self, _vk: u8) -> Option<u32> {
            None
        }
        pub fn keymap(&self) -> Option<[u8; 32]> {
            None
        }
        pub fn ignore_held_keys(&self) {}
        pub fn focus(&self) -> Option<u32> {
            None
        }
        pub fn create_focus_target(&self) -> Result<u32, String> {
            Err("X11 is not available on Windows".to_owned())
        }
        pub fn set_focus(&self, _window: u32) -> bool {
            false
        }
        pub fn has_error(&self) -> bool {
            false
        }
        pub fn release_focus(&self) {}
        pub fn focus_is_on_app(&self, _focus: u32) -> bool {
            false
        }
        pub fn pointer(&self, _window: u32) -> Option<Pointer> {
            None
        }
        pub fn warp_pointer(&self, _window: u32, _x: i16, _y: i16) {}
        pub fn hide_cursor(&self, _window: u32, _hidden: bool) {}
        pub fn wait_event(&self) -> Option<Event> {
            None
        }
    }
}

pub mod wayland {
    use std::ffi::c_void;

    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct Luminance {
        pub min: Option<f32>,
        pub max: Option<f32>,
        pub reference: Option<f32>,
        pub target_min: Option<f32>,
        pub target_max: Option<f32>,
        pub max_cll: Option<f32>,
        pub max_fall: Option<f32>,
        pub transfer: Option<u32>,
    }

    #[derive(Clone, Copy, Debug)]
    pub enum Event {
        Close,
        ToggleFullscreen,
    }

    pub struct Display;

    impl Display {
        pub fn open() -> Result<Self, String> {
            Err("Wayland is not available on Windows".to_owned())
        }
        pub fn raw_display(&self) -> *mut c_void {
            std::ptr::null_mut()
        }
        pub fn screen_size(&self) -> Option<(u16, u16)> {
            None
        }
        pub fn with_bare_surface<R>(
            &self,
            _f: impl FnOnce(*mut c_void) -> R,
        ) -> Result<R, String> {
            Err("Wayland is not available on Windows".to_owned())
        }
        pub fn create_window(
            &self,
            _w: u16,
            _h: u16,
            _title: &str,
            _fullscreen: bool,
        ) -> Result<*mut c_void, String> {
            Err("Wayland is not available on Windows".to_owned())
        }
        pub fn output_luminances(&self) -> Result<Vec<(Luminance, String)>, String> {
            Ok(Vec::new())
        }
        pub fn map(&self) {}
        pub fn request_close(&self) {}
        pub fn size_line(&self) -> String {
            String::new()
        }
        pub fn client_size(&self) -> Option<(u32, u32)> {
            None
        }
        pub fn focused(&self) -> bool {
            false
        }
        pub fn keys_down(&self) -> Vec<u8> {
            Vec::new()
        }
        pub fn key_character(&self, _vk: u8) -> Option<u32> {
            None
        }
        pub fn key_down(&self, _vk: u8) -> bool {
            false
        }
        pub fn pointer(&self) -> Option<super::x11::Pointer> {
            None
        }
        pub fn take_wheel(&self) -> i32 {
            0
        }
        pub fn hide_cursor(&self, _hidden: bool) {}
        pub fn set_cursor_position_hint(&self, _x: f64, _y: f64) {}
        pub fn set_pointer_confined(&self, _confined: bool) {}
        pub fn set_pointer_locked(&self, _locked: bool) {}
        pub fn set_fullscreen(&self, _fullscreen: bool) {}
        pub fn take_pointer_delta(&self) -> (i32, i32) {
            (0, 0)
        }
        pub fn wait_event(&self) -> Option<Event> {
            None
        }
        pub(crate) fn inject_pointer_motion(&self, _dx: f64, _dy: f64) {}
    }

    pub mod color {
        pub use super::Luminance;

        pub fn display_luminances(_display: &super::Display) -> Result<Vec<(Luminance, String)>, String> {
            Ok(Vec::new())
        }
    }
}
