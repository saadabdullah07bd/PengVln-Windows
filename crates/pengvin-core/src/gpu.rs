use std::path::{Path, PathBuf};
#[derive(Debug, Clone)]
pub struct Gpu {
    pub sysfs: PathBuf,
    pub vendor: u32,
    pub device: String,
    pub revision: String,
    pub boot: bool,
    pub memory: u64,
}

fn read(path: PathBuf) -> Option<String> {
    Some(std::fs::read_to_string(path).ok()?.trim().to_owned())
}

fn hex(text: &str) -> Option<u64> {
    u64::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok()
}

fn memory(dir: &Path) -> u64 {
    let reported = read(dir.join("mem_info_vram_total"))
        .and_then(|text| text.parse().ok())
        .unwrap_or(0);
    let largest_bar = read(dir.join("resource"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace().map(hex);
            let (start, end, flags) = (words.next()??, words.next()??, words.next()??);
            (flags & 0x200 != 0 && end >= start).then(|| end - start + 1)
        })
        .max()
        .unwrap_or(0);
    reported.max(largest_bar)
}

pub fn gpus() -> Vec<Gpu> {
    #[cfg(unix)]
    {
        let Ok(devices) = std::fs::read_dir("/sys/bus/pci/devices") else {
            return Vec::new();
        };
        let mut found: Vec<Gpu> = devices
            .flatten()
            .filter_map(|entry| {
                let dir = entry.path();
                if !read(dir.join("class"))?.starts_with("0x03") {
                    return None;
                }
                Some(Gpu {
                    vendor: u32::try_from(hex(&read(dir.join("vendor"))?)?).ok()?,
                    device: read(dir.join("device")).unwrap_or_default(),
                    revision: read(dir.join("revision")).unwrap_or_default(),
                    boot: read(dir.join("boot_vga")).is_some_and(|flag| flag == "1"),
                    memory: memory(&dir),
                    sysfs: dir,
                })
            })
            .collect();
        found.sort_by(|a, b| a.sysfs.cmp(&b.sysfs));
        found
    }
    #[cfg(windows)]
    {
        windows_gpus()
    }
}

#[cfg(windows)]
fn windows_gpus() -> Vec<Gpu> {
    use std::ffi::c_void;
    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }
    #[repr(C)]
    #[allow(non_snake_case)]
    struct DxgiAdapterDesc1 {
        Description: [u16; 128],
        VendorId: u32,
        DeviceId: u32,
        SubSysId: u32,
        Revision: u32,
        DedicatedVideoMemory: usize,
        DedicatedSystemMemory: usize,
        SharedSystemMemory: usize,
        AdapterLuid: [u32; 2],
        Flags: u32,
    }
    const IID_IDXGIFACTORY1: Guid = Guid {
        data1: 0x770aae78,
        data2: 0xf26f,
        data3: 0x4dba,
        data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
    };
    const DXGI_ADAPTER_FLAG_SOFTWARE: u32 = 2;

    unsafe extern "system" {
        fn LoadLibraryA(name: *const u8) -> *mut c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    }

    type CreateDxgiFactory1 = unsafe extern "system" fn(*const Guid, *mut *mut c_void) -> i32;
    type EnumAdapters1 = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
    type GetDesc1 = unsafe extern "system" fn(*mut c_void, *mut DxgiAdapterDesc1) -> i32;
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;

    let module = unsafe { LoadLibraryA(c"dxgi.dll".as_ptr().cast()) };
    if module.is_null() {
        return Vec::new();
    }
    let sym = unsafe { GetProcAddress(module, c"CreateDXGIFactory1".as_ptr().cast()) };
    if sym.is_null() {
        unsafe { FreeLibrary(module) };
        return Vec::new();
    }
    let create_factory: CreateDxgiFactory1 = unsafe { std::mem::transmute(sym) };
    let mut factory: *mut c_void = std::ptr::null_mut();
    if unsafe { create_factory(&IID_IDXGIFACTORY1, &mut factory) } < 0 || factory.is_null() {
        unsafe { FreeLibrary(module) };
        return Vec::new();
    }

    let mut found = Vec::new();
    let vtable = unsafe { *(factory as *const *const *const c_void) };
    let enum_adapters1: EnumAdapters1 = unsafe { std::mem::transmute(*vtable.add(12)) };
    let release_factory: Release = unsafe { std::mem::transmute(*vtable.add(2)) };

    let mut idx = 0u32;
    loop {
        let mut adapter: *mut c_void = std::ptr::null_mut();
        if unsafe { enum_adapters1(factory, idx, &mut adapter) } < 0 || adapter.is_null() {
            break;
        }
        let avtable = unsafe { *(adapter as *const *const *const c_void) };
        let get_desc1: GetDesc1 = unsafe { std::mem::transmute(*avtable.add(10)) };
        let release_adapter: Release = unsafe { std::mem::transmute(*avtable.add(2)) };
        let mut desc: DxgiAdapterDesc1 = unsafe { std::mem::zeroed() };
        if unsafe { get_desc1(adapter, &mut desc) } >= 0
            && (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) == 0
        {
            found.push(Gpu {
                sysfs: PathBuf::from(format!("dxgi:{idx}")),
                vendor: desc.VendorId,
                device: format!("0x{:04x}", desc.DeviceId),
                revision: format!("0x{:02x}", desc.Revision),
                boot: idx == 0,
                memory: desc.DedicatedVideoMemory as u64,
            });
        }
        unsafe { release_adapter(adapter) };
        idx += 1;
    }

    unsafe { release_factory(factory) };
    unsafe { FreeLibrary(module) };
    found
}

impl Gpu {
    pub fn device_id(&self) -> Option<u32> {
        hex(&self.device).and_then(|id| u32::try_from(id).ok())
    }
}
