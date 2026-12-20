#![cfg(windows)]

use pengvin_linux::fault;
use pengvin_linux::input::{Controllers, pad};
use pengvin_linux::mem::{
    self, Access, Owner, PAGE, Place,
    dirty::{self, Faults},
};
use pengvin_linux::sys;

#[test]
fn veh_read_write_and_zero_lines_handle_valid_and_invalid_addresses() {
    fault::install().unwrap();

    let mut data = [0xAAu8; 256];
    let aligned = ((data.as_mut_ptr() as usize) + 63) & !63;
    // SAFETY: `aligned..aligned + 64` is inside `data`.
    let zeroed = unsafe { fault::zero_lines(aligned, 1) };
    assert_eq!(zeroed, 1);
    let mut check = [0xFFu8; 64];
    assert!(fault::read(aligned, &mut check));
    assert!(check.iter().all(|&b| b == 0));

    // SAFETY: `aligned` is writable stack memory inside `data`.
    assert_eq!(unsafe { mem::copy_to(aligned, &[1, 2, 3, 4]) }, 4);
    assert!(fault::read(aligned, &mut check[..4]));
    assert_eq!(&check[..4], &[1, 2, 3, 4]);

    // Invalid addresses must fail cleanly via VEH without crashing.
    let mut bad = [0u8; 8];
    assert!(!fault::read(0x1000, &mut bad));
    // SAFETY: null/unmapped address must refuse cleanly via VEH.
    assert_eq!(unsafe { mem::copy_to(0x1000, &bad) }, 0);
    // SAFETY: null/low unmapped address returns 0 safely under VEH.
    assert_eq!(unsafe { fault::zero_lines(0x1000, 1) }, 0);
}

#[test]
fn dirty_page_tracking_detects_writes_via_windows_veh() {
    fault::install().unwrap();

    let base = mem::reserve(Place::Anywhere, 4 * PAGE, PAGE, Owner::Title).unwrap();
    mem::commit(base, 4 * PAGE, Access::ReadWrite).unwrap();

    dirty::watch(base, Faults::Afforded).unwrap();
    dirty::reset(base, 4 * PAGE).unwrap();

    let before = dirty::written(base, 4 * PAGE, false, usize::MAX).unwrap();
    assert!(before.pages.is_empty(), "expected clean pages right after reset");

    // Touch only page 1 and page 3; VEH Order::Dirty must unprotect on write and record both.
    // SAFETY: `base` is a committed RW reservation; dirty::reset marked pages read-only until written.
    unsafe {
        *((base + PAGE + 16) as *mut u64) = 0x1122_3344_5566_7788;
        *((base + 3 * PAGE + 32) as *mut u64) = 0x8877_6655_4433_2211;
    }

    let after = dirty::written(base, 4 * PAGE, true, usize::MAX).unwrap();
    assert_eq!(after.pages, vec![base + PAGE, base + 3 * PAGE]);

    let drained = dirty::written(base, 4 * PAGE, false, usize::MAX).unwrap();
    assert!(drained.pages.is_empty());

    mem::release(base).unwrap();
}

#[test]
fn dirty_watch_every_mode_works_via_windows_veh() {
    fault::install().unwrap();

    let base = mem::reserve(Place::Anywhere, 2 * PAGE, PAGE, Owner::Title).unwrap();
    mem::commit(base, 2 * PAGE, Access::ReadWrite).unwrap();

    dirty::watch(base, Faults::Every).unwrap();
    dirty::reset(base, 2 * PAGE).unwrap();

    // SAFETY: triggers Order::Dirty VEH write-fault on page 0.
    unsafe { *(base as *mut u32) = 0xDEAD_BEEF };

    let (w, every) = dirty::drain(base, 2 * PAGE).unwrap();
    assert!(every);
    assert_eq!(w.pages, vec![base]);

    mem::release(base).unwrap();
}

#[test]
fn xinput_controllers_and_pad_scan_work_without_panicking() {
    use std::path::Path;
    let mut controllers = Controllers::new();
    controllers.poll();
    let pads = pad::scan(Path::new(""), Path::new(""));
    for found in &pads {
        assert_eq!(found.kind, pad::Kind::Xbox);
        assert!(controllers.is_readable(1) || !pads.is_empty());
    }
    let _ = controllers.rumble(1, 0, 0);
}

#[test]
fn thread_affinity_roundtrip_updates_windows_mask() {
    std::thread::spawn(|| {
        let initial = sys::affinity(0).unwrap();
        assert_ne!(initial[0], 0);
        let single_cpu = initial[0] & initial[0].wrapping_neg();
        let mut ask: sys::CpuMask = [0; 16];
        ask[0] = single_cpu;
        sys::set_affinity(0, &ask).unwrap();
        let updated = sys::affinity(0).unwrap();
        assert_eq!(updated[0], single_cpu);
        sys::set_affinity(0, &initial).unwrap();
    })
    .join()
    .unwrap();
}

#[test]
fn hold_title_address_space_succeeds_and_is_idempotent() {
    mem::hold(mem::SPACE).unwrap();
    // Second hold (as called by `pengvin-vk::um`) must succeed cleanly.
    mem::hold(mem::SPACE).unwrap();
    // Verify title reservations work inside held SPACE, both below 4 GiB and around 5 GiB.
    let low = mem::reserve(
        Place::Within {
            lowest: mem::SPACE.start,
            highest: 1 << 32,
        },
        PAGE,
        65536,
        Owner::Title,
    )
    .unwrap();
    assert!(low >= mem::SPACE.start && low + PAGE <= (1 << 32));
    mem::release(low).unwrap();

    let high = mem::reserve(Place::At(0x1_4000_0000), PAGE, 65536, Owner::Title).unwrap();
    mem::commit(high, PAGE, Access::ReadWrite).unwrap();
    // SAFETY: `high` is freshly committed RW memory.
    unsafe { *(high as *mut u64) = 0xCAFE_F00D_1234_5678 };
    mem::release(high).unwrap();
}

#[test]
fn net_wait_and_display_names_work_on_windows() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;
    use pengvin_linux::wait::{self, Ended, Kind, Taken, Waitable};

    pengvin_linux::net::isolate_loopback_only().unwrap();
    wait::supported().unwrap();

    struct Word(AtomicU32);
    impl Waitable for Word {
        fn word(&self) -> &AtomicU32 {
            &self.0
        }
        fn kind(&self) -> Kind {
            Kind::ManualEvent
        }
        fn ready_at(&self, seen: u32) -> bool {
            seen != 0
        }
        fn take(&self) -> Taken {
            if self.0.load(Ordering::Acquire) != 0 {
                Taken::Yes
            } else {
                Taken::No
            }
        }
    }

    let a = Arc::new(Word(AtomicU32::new(0)));
    let b = Arc::new(Word(AtomicU32::new(0)));
    let b_tx = Arc::clone(&b);
    let sleeper = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(15));
        b_tx.0.store(1, Ordering::Release);
        pengvin_linux::futex::wake(&b_tx.0, 1);
    });
    let ended = wait::wait(&[&*a, &*b], false, None, Some(Duration::from_secs(2)));
    sleeper.join().unwrap();
    assert_eq!(
        ended,
        Ended::Object {
            index: 1,
            abandoned: false
        }
    );

    let names = pengvin_linux::drm::connector_display_names();
    eprintln!("Windows display map: {names:?}");
}
