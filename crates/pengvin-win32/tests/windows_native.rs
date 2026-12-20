#![cfg(windows)]

#[test]
fn win32_native_window_creates_and_maps() {
    let before = pengvin_win32::window::screen_size();
    assert!(before.is_some(), "screen_size should succeed on Windows: {before:?}");

    // Test both windowed (640x360) and fullscreen-capable path via CreateWindowExA.
    let def_addr = (pengvin_win32::window::DefWindowProcA as *const () as usize) as u64;
    let tramp = pengvin_linux::mem::code(&[
        0xFF, 0x25, 0x00, 0x00, 0x00, 0x00,
        def_addr as u8,
        (def_addr >> 8) as u8,
        (def_addr >> 16) as u8,
        (def_addr >> 24) as u8,
        (def_addr >> 32) as u8,
        (def_addr >> 40) as u8,
        (def_addr >> 48) as u8,
        (def_addr >> 56) as u8,
    ])
    .unwrap();
    let wc = pengvin_win32::window::WNDCLASSEXA {
        cbSize: std::mem::size_of::<pengvin_win32::window::WNDCLASSEXA>() as u32,
        style: 0,
        lpfnWndProc: tramp.as_ptr() as usize,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: 0,
        hIcon: 0,
        hCursor: 0,
        hbrBackground: 0,
        lpszMenuName: std::ptr::null(),
        lpszClassName: c"TestWin32Class".as_ptr(),
        hIconSm: 0,
    };
    let atom = unsafe { pengvin_win32::window::RegisterClassExA(&raw const wc) };
    assert_ne!(atom, 0);
    let hwnd = unsafe {
        pengvin_win32::window::CreateWindowExA(
            0,
            atom as usize as *const i8,
            c"Test".as_ptr(),
            0,
            0,
            0,
            3440,
            1440,
            0,
            0,
            0,
            std::ptr::null(),
        )
    };
    assert_ne!(hwnd, 0);
    assert!(pengvin_win32::window::title_window().is_some());
    assert!(pengvin_win32::window::client_size().is_some());
    pengvin_win32::window::ShowWindow(hwnd, 5);
    pengvin_win32::window::set_fullscreen(true);
    std::thread::sleep(std::time::Duration::from_millis(100));
}
