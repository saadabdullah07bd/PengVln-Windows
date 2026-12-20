<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/splash.svg">
    <img src="assets/logo-light.svg" alt="PengVIn" width="460">
  </picture>
</p>

<h1 align="center">PengVln-Windows</h1>

<p align="center">
  Windows port of PengVIn (`x86_64-pc-windows-msvc`) — just download and run!
</p>

---

## Download & Run (No Build Needed)

1. Go to [**Releases**](https://github.com/saadabdullah07bd/PengVln-Windows/releases).
2. Download **`PengVIn-Windows-v0.5.0-x64.zip`** (or **`PengVIn-Windows.exe`** directly).
3. Extract (if using the `.zip`) and **double-click `PengVIn-Windows.exe`** to open the launcher (no console window, no runtime dependencies).

> **Tip:** You can also run CLI commands from PowerShell/Terminal:
> ```powershell
> .\PengVIn-Windows.exe --help
> ```

---

## What Changed in This Windows Port

- **Full `x86_64-pc-windows-msvc` Compilation**: All 20 core crates and applications (`pengvin`, `pengvin-gui`, `pengvin-hle`, `pengvin-gpu`, `pengvin-vk`, `pengvin-loader`, `pengvin-win32`, `pengvin-linux`, `pengvin-experiments`, `pengvin-profile`, `pengvin-kernel`, etc.) compile and link natively on Windows.
- **Native Windows Subsystems**:
  - **Paths & Storage**: Config, cache, state, and downloaded dependencies resolve to native `%APPDATA%\PengVIn` and `%LOCALAPPDATA%\PengVIn`, with Win32 host-drive pass-through (`C:\`, `D:\`, ...) alongside virtual drive mounts.
  - **GPU Detection & Vulkan Setup**: Uses `dxgi.dll` hardware adapter enumeration (`CreateDXGIFactory1` / `EnumAdapters1`) and Windows' native `vulkan-1.dll` (skipping Linux-only Mesa RADV builds), while `pengvin setup` downloads AMD FSR (`fsr4`), Intel XeSS (`xess`), XeFG (`xefg`), and Apex NR (`apex-nr`) natively via built-in `curl.exe` and `tar.exe`.
  - **Audio & Input**: Native WASAPI COM playback backend (`MMDeviceEnumerator` / `IAudioClient` / `IAudioRenderClient`) and native XInput controller polling + rumble (`xinput1_4.dll` / `xinput1_3.dll` / `xinput9_1_0.dll`).
  - **Fault Handling, SEH, Instruction Emulation & Memory**: Windows Vectored Exception Handling (`AddVectoredExceptionHandler`) routing `ModGuard`, `Title` SEH (`dispatch_fault` / `try_recover_guarded_win`), console instruction emulation (`clzero`, `clwb`, `monitorx`, `mwaitx`, `rdpru`, `rdpid`, `extrq`, `insertq`), and `VirtualProtect`-based write-watch dirty-page tracking (`Order::Dirty`), plus 64 KiB-aligned virtual memory reservations (`VirtualAlloc`/`VirtualQuery`), `CreateFileMappingW`-backed RAM stores, and Win32 thread affinity (`SetThreadAffinityMask` / `NtQueryInformationThread`).
- **COFF/Win64 Assembly**: Updated `global_asm!` trampolines, SEH frames (`sysv64` / `win64`), and hooks in `pengvin-win32`, `pengvin-loader`, and `pengvin` to support Windows COFF/PE and Win64 ABI alongside upstream Unix SysV/ELF.
- **Double-Click Windows Launcher (`PengVIn-Windows.exe`)**:
  - Uses native Win32 GUI subsystem (no black console window on launch, `CREATE_NO_WINDOW` for background steps, with `AttachConsole` support when invoked from a terminal).
  - Embedded multi-resolution Windows `.ico` resource, `"PengVIn - Windows"` window title, and DWM light/dark title bar synchronization (`DwmSetWindowAttribute` matching Windows appearance / Light theme by default).
  - Clean streamlined Windows launcher UI: `Settings`, `PengVIn`, `Mods` tabs, `"Default"` profile capitalization, working `explorer.exe` folder opening under **Files**, real EDID/DisplayConfig monitor names (`QueryDisplayConfig` / `EnumDisplayDevicesW`), and expanded **Quick settings** (`Output display`, `Skip intro`, `Resolution`, `Fullscreen`, `FSR`, `Frame generation`).
  - Windows-native `wait::supported()` + `Condvar`/`WaitOnAddress` multi-word `futex::wait_any` emulation and `net::isolate_loopback_only()` compatibility for shader compilation & execution.
- **Windows Memory, Sparse Arena & Stock Vulkan Support (`v0.5.0-windows`)**:
  - **Stock Windows Vulkan Driver Fallback**: Added sparse buffer VA lookup (`arena_buffer_at`), 128 GiB sparse arena span probing (`probe_sparse_buffer_span`), and Windows-safe readback/value-write fallbacks so PengVIn runs on stock Windows AMD/NVIDIA/Intel Vulkan drivers without requiring `VK_KHR_device_address_commands` or patched Linux Mesa drivers.
  - **Native Win32 Display Server & Vulkan Swapchain**: Implemented `DisplayServer::Win32` (`pengvin-win32`) with a dedicated Win32 message loop, Per-Monitor DPI v2, raw mouse input, cursor confinement, `Alt+Enter` fullscreen toggle, and `VK_KHR_win32_surface` swapchain presentation (`pengvin-vk`).
  - **Win32 VirtualAlloc2 Placeholders & Memory Stores**: Replaced POSIX `mmap`/`memfd` assumptions in `pengvin-linux` with `VirtualAlloc2` (`MEM_RESERVE_PLACEHOLDER`), `MapViewOfFile3`, `CreateFileMappingW` >2 GiB stores, and per-region `VirtualProtect`/`VirtualAlloc` handling.
  - **Win32 TLS & PE Execution**: Preserved Windows' `gs:[0x58]` TLS pointer (`ntdll!LdrpHandleTlsData`), allocated a dedicated `TlsAlloc()` TEB slot for the title's TLS array, and relocated PE static TLS instructions across loaded modules and runtime DLLs (including `amd_fidelityfx_*.dll`), enabling live game boot, WASAPI spatial audio, and Win32 Swapchain presentation.
  - **Bounded Windows Shader Compilation**: Added native Windows memory telemetry (`GlobalMemoryStatusEx` / `K32GetProcessMemoryInfo`), `RtlGenRandom`, directory lease locking, and bounded pipeline compilation for stock AMD proprietary Vulkan drivers.
- **Upstream Linux Preserved**: Linux-only subsystems (eBPF probes, Wayland isolation, Landlock/seccomp, PipeWire/ALSA, Mesa RADV source builds, and Linux `.so` mods) remain intact behind `#[cfg(unix)]` / `#[cfg(target_os = "linux")]`.

---

## Credits

- **Original Creator & Upstream Project**: All core credit goes to the original **PengVIn** author (`lobomfz`) and upstream contributors:
  - 2SHY, AnitaNothahit, Arisechikun, Boobaloo, Cadyx, cbd, cerealfordinner, Class, ClosetPie, Communist Austin Ayers, d@wgson, Dazd, deadkid14, Dot, ę, eryk (larp), Exo, FLOPPY, Florens, Freaknd, Fufunatorious, goldfishdev, Hellbound, HeroOfOlympus, Hufflez, igotinfected, Keldix, Kroete, ligmaballs, lobomfz, LOCKhart, luke was here :), Noranumi, owlw, P@bc, post, Raptorbk45, Rollins, sandhu-s, Semog, SenNerd, Smimo, tav5c, umceko, v.v, Valak, VC12, volcie, zocram
- **Windows Port & Packaging**: [saadabdullah07bd](https://github.com/saadabdullah07bd)
