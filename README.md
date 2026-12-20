<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/splash.svg">
    <img src="assets/logo-light.svg" alt="PengVIn" width="460">
  </picture>
</p>

<h1 align="center">PengVIn</h1>

<p align="center">
  The penguin supremacy
</p>

## Windows Port (`PengVln-Windows`)

This fork ports the **PengVIn** Rust workspace (`x86_64-pc-windows-msvc`) to compile and run natively on Windows while keeping all upstream `#[cfg(unix)]` Linux code intact.

### What Works on Windows
- All 20 core crates and apps (`pengvin`, `pengvin-gui`, `pengvin-hle`, `pengvin-gpu`, `pengvin-vk`, `pengvin-loader`, `pengvin-win32`, `pengvin-linux`, `pengvin-experiments`, `pengvin-profile`, `pengvin-kernel`, etc.) compile on `x86_64-pc-windows-msvc`.
- `pengvin.exe gui` launches the Slint-based PengVIn GUI and CLI subcommands (`run`, `inspect`, `bind`, `census`, `shaders`, etc.).
- Linux-only subsystems (eBPF kernel probes in `pengvin-kernel`, Landlock/seccomp/Wayland experiment sandboxing, PipeWire/ALSA audio sinks, and Linux `.so` game mods under `mods/`) are gated behind `#[cfg(unix)]` or `#[cfg(target_os = "linux")]`.

## Requirements (Windows)

- Windows 10/11 (x86_64) with an AVX2-capable CPU.
- [Rustup](https://rustup.rs) (uses `rust-toolchain.toml`).
- Visual Studio 2022 Build Tools (Desktop development with C++ / Windows SDK).
- [Vulkan SDK](https://vulkan.lunarg.com/) (`glslangValidator.exe` in `PATH`, required by `pengvin-gpu`).

## Quick Start (Prebuilt Release)

Download `pengvin.exe` from [GitHub Releases](https://github.com/saadabdullah07bd/PengVln-Windows/releases) and run:

```powershell
.\pengvin.exe gui
```

To see all CLI commands:

```powershell
.\pengvin.exe --help
```

## Build from Source (Windows)

```powershell
git clone https://github.com/saadabdullah07bd/PengVln-Windows.git
cd PengVln-Windows
cargo build --release -p pengvin
.\target\release\pengvin.exe gui
```

## Upstream Linux Install

PengVIn's upstream Linux releases are signed by its maintainer and shared over [Radicle](https://radicle.xyz).

```sh
curl -sSf https://radicle.xyz/install | sh
rad auth
rad node start
PATH="$HOME/.radicle/bin:$PATH" rad node connect --timeout 4s z6MkoD4tKh4U8QKLQi5c91QMrAPJNVKsXEmfXEWHnZN5YenP@hkm0b4ywrts.sn.mynetname.net:8776 || :
PATH="$HOME/.radicle/bin:$PATH" rad clone --seed z6MkoD4tKh4U8QKLQi5c91QMrAPJNVKsXEmfXEWHnZN5YenP --scope followed --timeout 90s --signed-refs-feature-level parent rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b PengVIn &&
  ./PengVIn/install.sh
```

## Credits

- 2SHY
- AnitaNothahit
- Arisechikun
- Boobaloo
- Cadyx
- cbd
- cerealfordinner
- Class
- ClosetPie
- Communist Austin Ayers
- d@wgson
- Dazd
- deadkid14
- Dot
- ę
- eryk (larp)
- Exo
- FLOPPY
- Florens
- Freaknd
- Fufunatorious
- goldfishdev
- Hellbound
- HeroOfOlympus
- Hufflez
- igotinfected
- Keldix
- Kroete
- ligmaballs
- lobomfz
- LOCKhart
- luke was here :)
- Noranumi
- owlw
- P@bc
- post
- Raptorbk45
- Rollins
- sandhu-s
- Semog
- SenNerd
- Smimo
- tav5c
- umceko
- v.v
- Valak
- VC12
- volcie
- zocram

## Extra credits

my beautiful wife