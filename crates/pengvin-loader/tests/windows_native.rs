#![cfg(windows)]

use pengvin_linux::fault;
use pengvin_linux::mem;
use pengvin_loader::{install_signal_handlers, title_callers, title_read};

#[test]
fn call_win64_guarded_executes_and_recovers_from_hardware_access_violation() {
    install_signal_handlers().unwrap();

    // `mov rax, rcx; add rax, rdx; ret`
    let add_code = mem::code(&[0x48, 0x89, 0xC8, 0x48, 0x01, 0xD0, 0xC3]).unwrap();
    let sum = unsafe {
        title_read::call_win64_guarded(add_code.as_ptr() as usize, &[19, 23, 0, 0, 0, 0, 0, 0])
    };
    assert_eq!(sum, Ok(42));

    // `mov rax, [rcx]; ret` called with rcx = 0 -> triggers hardware EXCEPTION_ACCESS_VIOLATION
    let crash_code = mem::code(&[0x48, 0x8B, 0x01, 0xC3]).unwrap();
    let faulted = unsafe {
        title_read::call_win64_guarded(crash_code.as_ptr() as usize, &[0, 0, 0, 0, 0, 0, 0, 0])
    };
    assert_eq!(faulted, Err(fault::SIGSEGV as u32));
}

#[test]
fn title_callers_returns_empty_outside_title_frames_without_crashing() {
    assert_eq!(title_callers(4), "");
}
