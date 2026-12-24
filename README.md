# AndroGsi

A PC operating system from its ISO, on an Android phone. You import the ISO, androbios starts it, and its own programs run directly on the phone's CPU. AndroGsi is not an emulator, and it is not a Termux or Winlator setup: the system boots with its own init, services and desktop on a real Linux kernel, and that kernel runs as a program inside the app.

It is the PC sibling of Androi, which does the same with iOS.

> [!IMPORTANT]
> **Pick the ARM64 ISO, not the x86 one.** Its file name says `arm64` or `aarch64`.
> ISOs that say `x86_64`, `x64`, `amd64` or `i386` are for Intel and AMD chips. They cannot run on a phone's chip, and AndroGsi refuses them before it copies anything.

## Status

**In development.** On 24 December 2026 Ubuntu 26.04 booted on a phone for the first time (Xiaomi with a Snapdragon 8s Gen 4): its own init, services and network. Its desktop has not been seen on a phone yet.

| Part | State |
|---|---|
| Import with a real log and a byte-for-byte check | Works on a phone |
| androbios: phone check and boot | Works on a phone |
| Kernel | Boots on a phone, and on an ARM64 computer in every test run |
| Keyboard, mouse and screen of the virtual PC | Work in Ubuntu's desktop on a computer |
| Network | Works on an ARM64 computer: address by DHCP, TCP and UDP over IPv4. No ping, and nothing outside can connect in |
| Settings, 17 languages, sharing the log | Work on a computer |
| Files you save in the system | Kept, new and not tried on a phone yet. The system gets room behind its ISO, as on a large USB stick. Works with live systems that make their own partition there (casper: Ubuntu and its relatives). Alpine and others still forget everything at shutdown |
| GPU inside the system | New, not tried on a phone yet. The system's OpenGL runs on the phone's OpenGL ES. Ubuntu's desktop draws this way on a computer |
| Sound | Not started |
| Windows on ARM | Recognised, does not start. It needs a replacement for its kernel, which is far more work than Linux |

## What the phone needs

One minimum for AndroGsi itself, whatever the ISO. *Provisional* means not measured on a phone yet.

| | Minimum | Notes |
|---|---|---|
| CPU | 64-bit ARM (`arm64-v8a`), any maker | Snapdragon, Dimensity, Exynos, Tensor and others |
| RAM | 6 GB (*provisional*) | 8 GB or more is better for a big desktop such as GNOME |
| Free storage | The size of the ISO, plus 4 GB (*provisional*) | What you save in the system takes more, up to half of what was free at its first start, 32 GB at most. The ISO in your Downloads folder comes on top, until you delete it |
| GPU | OpenGL ES 3.0 | Vulkan is used for the app's own screens when there is one |
| Android | 9 | From Android 12 the limit on background processes has to be lifted first, see below |
| Root | Not needed | |

androbios shows the same facts for your phone when it opens.

### The process limit of Android 12 and later

Every program of the system is a process of the app, and a desktop has more than a hundred. Android 12 and later stop an app's processes above 32. androbios checks this and tells you when the limit is on.

- **Android 14 and later:** Settings > Developer options > *Disable child process restrictions*. androbios has a button that opens the page.
- **Android 12 and 13:** once, from a computer with `adb`:

```
adb shell device_config set_sync_disabled_for_tests persistent
adb shell device_config put activity_manager max_phantom_processes 2147483647
adb shell settings put global settings_enable_monitor_phantom_procs false
```

## Which ISO

The aim is every Linux ISO for ARM64. androbios knows no distribution by name: it reads the boot menu that the ISO brings (`grub.cfg`) and starts what that says. That does not mean all of them work. This table lists the ones that were really tried:

| ISO | Size | Result |
|---|---|---|
| Alpine Linux 3.25.1 virt, aarch64 | 107 MB | Boots on an ARM64 computer. Sign in as `root` with no password. Text only |
| Ubuntu 26.04.1 Desktop, arm64 | 4.2 GB | On a phone: boots through its services. On an ARM64 computer: up to the login prompt, then the kernel ended; that is fixed and being tested |

Next to try: `void-live-aarch64-20250202-xfce.iso` (1.5 GB). Windows 11 for ARM64 is recognised and does not start.

Get them from the makers' own sites. AndroGsi contains no operating system and downloads none.

## How to use it

1. Install the APK.
2. Tap **Import ISO** and pick the file.
3. The log shows what is really read and written: the disc's name, its boot menu, every file with its size, and then the comparison. You can leave the app; a notification stays.
4. When it is done you can delete the ISO from your Downloads folder. AndroGsi has its own copy.
5. Tap **Start**. androbios checks the phone and shows the systems to boot.

### Keyboard and mouse

A real keyboard and mouse make a desktop system much more comfortable. Connect them over Bluetooth, or with a USB-C hub. The touch controls are for when you have none: the screen works as a touchpad, with a row for Esc, Tab, Ctrl, Alt and the arrows.

| On the touchpad | In the system |
|---|---|
| Move one finger | Move the pointer |
| Tap | Click |
| Tap with two fingers | Right click |
| Move two fingers | Scroll |

**Full screen** turns the phone to landscape and shows only the system's own screen, for a real keyboard and mouse. The small **Exit** button leaves it, by touch or with the mouse.

### Settings and logs

Settings hold the system's memory and CPU cores, whether its graphics run on the GPU, the pointer's speed, the key row and the language (English and 16 others). If the GPU's driver ends the app while the system draws its first pictures, the CPU draws from the next start on, until you turn the GPU on again. The app's own screens always use the phone's own driver. Turnip, Mesa's driver for Adreno, is planned for the system's graphics only.

## How it works

```
ISO ──import──▶ os/1/system.iso
                     │
androbios            │   checks the phone, reads the ISO's own boot menu (grub.cfg),
                     ▼   takes its initrd and starts the kernel
Linux kernel as a program of the app (User-Mode Linux, ARM64)
   │  the system's programs run directly on the CPU; their system calls go to this kernel
   │
   ├─ disk       the ISO, read-only
   ├─ andronet   a virtio network card   ──▶ ordinary connections of the app
   ├─ androgpu   a virtio graphics card  ──▶ the app's window (wgpu: Vulkan or OpenGL ES)
   └─ input      a virtio keyboard and a virtio mouse ◀── touch, keyboard, mouse
```

Android does not let an app replace the phone's kernel, and it keeps its own virtual machines to apps that came with the phone. So AndroGsi brings a kernel of its own that needs neither: Linux, built as a program. The ISO's kernel is not used. Everything after it is: its initrd, its init, its services, its desktop.

| Folder | What it is |
|---|---|
| `rust/` | The app: screens, import, androbios, and the virtual devices |
| `rust/src/iso.rs` | Reads an ISO in place |
| `rust/src/system.rs` | The import |
| `rust/src/vhost.rs`, `androgpu.rs`, `input.rs`, `andronet.rs` | The virtual PC's devices (vhost-user) |
| `kernel/` | Our options and patches for Linux, and the script that builds it |
| `gpu/` | Builds virglrenderer, which runs the system's OpenGL on the phone's |
| `app/` | The Android side: file picker, notification, manifest |

## Build

GitHub Actions builds the kernel and the APK on every push to `main`: open the run and take the artifact **AndroGsi-apk**. Builds install over each other once the repository has its signing key: [docs/signing.md](docs/signing.md).

On a Linux computer, without a phone:

```
cd rust
cargo test --lib                                   # needs genisoimage
cargo run --release -- check some.iso              # what AndroGsi makes of an ISO
cargo run --release -- shot home home.png          # a picture of a screen
cargo run --release                                # the app in a window
```

The kernel for the phone: `NDK=/path/to/ndk kernel/build.sh kernel/out`.

## Questions

**Is this an emulator?** No. An emulator translates every instruction of another CPU. Here the instructions of an ARM64 system run on an ARM64 CPU as they are. There is a cost at each system call, because AndroGsi's kernel answers it and not the phone's.

**Is the kernel written from scratch?** No. It is Linux, with the User-Mode port to ARM64 by another project, plus our options and patches. See the credits.

**Is androbios a real BIOS?** It does a BIOS's job (checks the hardware, finds systems, starts one), but it is part of the app and contains no firmware code.

**Why not x86 ISOs?** A phone's chip does not understand x86 instructions. Running them takes an emulator, which this is not.

**Does it change my phone?** No. Everything is in the app's own storage and goes away when you uninstall it.

## Credits and licences

AndroGsi is GPL-3.0, see [LICENSE](LICENSE). Copyright (C) 2026 RanPray and the AndroGsi contributors.

| Part | From | Licence |
|---|---|---|
| App shell, drawing kit | [Androi](https://github.com/RanPray/Androi), the same author | GPL-3.0 |
| Kernel | [Linux](https://kernel.org), and its User-Mode port to ARM64, [linux-um-arm64](https://github.com/ProSteve123GH/linux-um-arm64) | GPL-2.0. A program of its own; its source is the commit named in `kernel/build.sh` plus `kernel/patches` |
| virglrenderer, the system's OpenGL on the phone's GPU | [virglrenderer](https://gitlab.freedesktop.org/virgl/virglrenderer) and [libepoxy](https://github.com/anholt/libepoxy) | MIT. Notices are in the APK, `assets/gpu-licenses.txt` |
| Liquid Glass lens (`rust/src/shaders/glass.wgsl`) | [Liquid-Glass-Android](https://github.com/QWEA0/Liquid-Glass-Android), ported from AGSL | MIT, Copyright (c) 2025-2026 pandadog |
| Glass press motion (`rust/src/draw.rs`) | Glasmio | Apache-2.0, `licenses/Glasmio-LICENSE.txt` |
| Inter, JetBrains Mono | Their project authors | SIL OFL 1.1, beside the fonts |
| Icons | Lucide | ISC, beside the icons |

The operating systems you import belong to their makers and keep their own licences.
