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

    // Verify multi-granularity PE-style commit + reprotect (spanning >1 64 KiB blocks inside held SPACE).
    const IMG_SPAN: usize = 512 << 10;
    let img = mem::reserve(Place::At(0x1_4100_0000), IMG_SPAN, 65536, Owner::Image).unwrap();
    mem::commit(img, IMG_SPAN - PAGE, Access::ReadWrite).unwrap();
    unsafe {
        *((img + 16) as *mut u64) = 0x1234_5678_9ABC_DEF0;
        *((img + IMG_SPAN - 2 * PAGE + 16) as *mut u64) = 0x0FED_CBA9_8765_4321;
    }
    assert_eq!(mem::protect(img, IMG_SPAN - PAGE, Access::ReadExecute).unwrap(), Access::ReadWrite);
    mem::release(img).unwrap();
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

#[test]
fn windows_placeholders_and_shared_section_stores_alias_and_split_cleanly() {
    const K64: usize = 64 << 10;
    mem::hold(mem::SPACE).unwrap();

    // 1. Store backed by a windowed anonymous section (two 64 KiB grains = 128 KiB).
    let store = mem::ram(2 * K64, true).unwrap();
    let cpu_win = mem::window(store).expect("window mapped");

    let view_a = mem::reserve(Place::At(0x1_5000_0000), 2 * K64, K64, Owner::Title).unwrap();
    let view_b = mem::reserve(Place::At(0x2_0000_0000), 2 * K64, K64, Owner::Title).unwrap();

    mem::map(view_a, 2 * K64, store, 0, Access::ReadWrite).unwrap();
    mem::map(view_b, K64, store, K64 as u64, Access::ReadWrite).unwrap();

    // Writing via `view_a + K64` must appear identically in both `view_b` and `cpu_win + K64`.
    unsafe {
        *((view_a + 16) as *mut u64) = 0x1111_2222_3333_4444;
        *((view_a + K64 + 32) as *mut u64) = 0xAABB_CCDD_EEFF_0011;
        assert_eq!(*((cpu_win + 16) as *const u64), 0x1111_2222_3333_4444);
        assert_eq!(*((view_b + 32) as *const u64), 0xAABB_CCDD_EEFF_0011);
    }

    // Partial overhang unmap: unmap ONLY first 64 KiB of the 128 KiB view `view_a`, then verify
    // `view_a + K64` was preserved and remapped intact!
    mem::unmap(view_a, K64).unwrap();
    unsafe {
        assert_eq!(*((view_a + K64 + 32) as *const u64), 0xAABB_CCDD_EEFF_0011);
        *((view_a + K64 + 40) as *mut u64) = 0x9988_7766_5544_3322;
        assert_eq!(*((view_b + 40) as *const u64), 0x9988_7766_5544_3322);
    }

    // Commit anonymous 4 KiB page inside unmapped `view_a` hole, then decommit and remap a section view there!
    mem::commit(view_a, PAGE, Access::ReadWrite).unwrap();
    unsafe { *(view_a as *mut u64) = 0xDEAD_C0DE_0000_0001 };
    mem::decommit(view_a, PAGE).unwrap();
    mem::map(view_a, K64, store, 0, Access::ReadWrite).unwrap();
    unsafe {
        assert_eq!(*((view_a + 16) as *const u64), 0x1111_2222_3333_4444);
    }

    // Reprotect mapped view Read -> ReadWrite across split views.
    assert_eq!(mem::protect(view_a, 2 * K64, Access::Read).unwrap(), Access::ReadWrite);
    assert_eq!(mem::protect(view_a, 2 * K64, Access::ReadWrite).unwrap(), Access::Read);

    mem::unmap(view_a, 2 * K64).unwrap();
    mem::unmap(view_b, K64).unwrap();
    mem::release(view_a).unwrap();
    mem::release(view_b).unwrap();
    mem::close(store).unwrap();
}
