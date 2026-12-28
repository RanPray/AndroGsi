# AndroGsi

A whole Android from a GSI's zip, on an Android phone, inside an app. You import the zip, AndroGsi brings the kernel and the vendor side that a GSI does not have, and the ROM's own programs run directly on the phone's CPU. No root, no unlocked bootloader, nothing is flashed.

It is the sibling of Androi, which does the same with iOS, and of AndroPC, which does it with Linux for PCs.

## Status

**In development.** One phone was tried so far: LineageOS 24 reached its home screen on a POCO F7 (Snapdragon 8s Gen 4, Android 16), drawn by its Adreno 825. No other chip was tried. The rest is tested on an ARM64 computer without a GPU, with the app's own code, kernel and vendor side.

| Part | State |
|---|---|
| Import of a zip, with a checksum and a comparison of every byte | Works on the phone |
| Screens, sheets, settings (15 languages), Share the log | Work on the phone |
| The ROM's OpenGL on the phone's GPU | Works on the phone. The sheet of the start names what the ROM draws with |
| The Root page: the clocks of CPU and GPU, Android's process limit, background apps | Some phones hold their CPU back while a ROM runs. Settings can lift that; what the phone had comes back when the ROM stops or the phone gets hot. Not yet seen on a phone |
| Install an APK into the ROM | Works on a computer |
| Sound, camera, Bluetooth, phone calls, 32-bit apps | Not there |

| GSI | How far it starts |
|---|---|
| LineageOS 24 (Android 17) | Home screen, on the phone |
| crDroid 13, Infinity X 4 (Android 17), Evolution X 11 (Android 16) | Home screen, on a computer |
| AxisGSI Pixel (Android 17) | Home screen, on the phone |
| OneUI 7 (Android 15) | Lock screen, on a computer. Its home screen is being worked on |
| HyperOS 4 (Android 17) | Home screen, on a computer. Some icons stay empty |
| XOS 17 (Android 17) | Home screen, on a computer. It may say once that the device has an internal problem; OK closes that |
| OriginOS 7 (Android 17, vivo PD2606) | Home screen, on a computer |
| Nothing OS 4.0 (Android 16) | Its own first setup, on a computer |
| ColorOS 17 (Android 17) | Home screen, on a computer |
| ColorOS 16, OxygenOS 16, MagicOS 10 (Android 16) | Their own first setup, on a computer |
| HyperOS 3, Xiaomi 17's own firmware | Home screen, on a computer. Some icons stay empty |
| ROG Phone 9's own firmware (Android 16) | Home screen, on a computer. ASUS's own "confidential" mark lies over it |
| Flyme (Android 15) | Lock screen, on a computer |
| HarmonyOS NEXT 5.1 | Home screen, on a computer, drawn by the CPU. It takes HAPs with a signature that HarmonyOS accepts; AppGallery opens as far as its terms |

## What a zip has to hold

A GSI for ARM64: a zip with the image in it under any name that ends in `.img`, an `.img.xz`, or the `.img` itself, raw or sparse. Android 14 or newer: the vendor side AndroGsi brings is of that version, and a GSI may be newer than it but not older. The zip's own `boot.img`, `vendor` or `odm` are not needed and not read.

## What the phone needs

*Provisional* means not measured on a phone yet.

| | Minimum | Notes |
|---|---|---|
| CPU | 64-bit ARM (`arm64-v8a`), any maker | Snapdragon, Dimensity, Exynos, Tensor and others |
| RAM | 6 GB (*provisional*) | The ROM gets half of it unless Settings say otherwise |
| Free storage | The unpacked image (often 3 to 5 GB) plus 4 GB (*provisional*) | The ROM's apps and data take more, up to half of what was free at its first start |
| GPU | OpenGL ES 3.0, any maker | The ROM draws through the phone's own driver |
| Memory pages | 4 KB | Nearly every phone. A few new ones can be switched to 16 KB, and a GSI does not run there |
| Android | 9 | From Android 12 the limit on background processes has to be lifted first, see below |
| Root | Not needed | |

The Device tab shows the same facts for your phone.

### The process limit of Android 12 and later

Every program of the ROM is a process of the app, and there are more than a hundred. Android 12 and later stop an app's processes above 32.

- **Android 14 and later:** Settings > Developer options > *Disable child process restrictions*. The Device tab has a button that opens the page.
- **Android 12 and 13:** once, from a computer with `adb`:

```
adb shell device_config set_sync_disabled_for_tests persistent
adb shell device_config put activity_manager max_phantom_processes 2147483647
adb shell settings put global settings_enable_monitor_phantom_procs false
```

## How it works

```
zip ──import──▶ os/1/system.img          the GSI, never changed
                     │
Linux kernel as a program of the app (User-Mode Linux, ARM64)
   │  first program: guest/src/init.rs, in place of a boot.img: mounts the GSI and the vendor side,
   │  then the GSI's own init goes on, as on any phone
   │
   ├─ vendor       AOSP's virtual phone Cuttlefish, with AndroGsi's start-up, fstab and drivers
   ├─ /data        an image of its own, formatted by the ROM at its first start
   ├─ androgpu     a virtio graphics card ──▶ virglrenderer ──▶ the phone's OpenGL ES
   ├─ andronet     a virtio network card  ──▶ ordinary connections of the app
   └─ input        a virtio touchscreen and keyboard ◀── your fingers
```

The kernel has Android's binder and SELinux. SELinux only warns and never refuses there: the policy of a GSI and that of the vendor side were not made for this phone. The app's own sandbox, which Android puts around all of it, stays as it is.

| Folder | What it is |
|---|---|
| `rust/` | The app: screens, import, the start, and the virtual devices |
| `rust/src/rom.rs`, `system.rs` | Reads a GSI out of a zip; the import |
| `rust/src/vhost.rs`, `androgpu.rs`, `input.rs`, `andronet.rs` | The virtual phone's devices (vhost-user) |
| `guest/` | The first program of the ROM's kernel, and the helper that takes APKs |
| `vendor/` | Makes the vendor side |
| `mesa/` | Builds the ROM's OpenGL driver |
| `gpu/` | Builds virglrenderer, which runs the ROM's OpenGL on the phone's |
| `turnip/` | Builds Turnip and Zink, the other driver that Adreno phones can choose |
| `kernel/` | Our options and patches for Linux, and the script that builds it |
| `app/` | The Android side: file picker, notification, manifest |

## Build

GitHub Actions builds everything on a push to `main`: open the run and take the artifact **AndroGsi-apk**. Builds install over each other once the repository has its signing key: [docs/signing.md](docs/signing.md).

On a Linux computer, without a phone:

```
cd rust
cargo test --lib
cargo run --release -- import some-gsi.zip         # what the app does with a zip
cargo run --release -- shot home home.png          # a picture of a screen
```

## Credits and licences

AndroGsi is GPL-3.0, see [LICENSE](LICENSE). Copyright (C) 2026 RanPray and the AndroGsi contributors.

| Part | From | Licence |
|---|---|---|
| App shell, drawing kit, the Root page | [Androi](https://github.com/RanPray/Androi), the same author | GPL-3.0 |
| Look: the cards, lists, sheets and colours of the app | Drawn anew in Rust after the design of OneOS, Copyright 2026 The OneOS Authors. None of its code or pictures is here | Apache-2.0 |
| Virtual devices, network, kernel build | AndroPC, the same author | GPL-3.0 |
| Vendor side of the ROM | [Cuttlefish](https://source.android.com/docs/devices/cuttlefish) of the Android Open Source Project, the build named in `vendor/build.sh` | Apache-2.0 and others. Notices are in the APK, `assets/vendor-licenses.txt.gz` |
| Mesa's virgl, the ROM's OpenGL driver | [Mesa](https://mesa3d.org) | MIT and others. Notices are in the vendor image |
| Kernel | [Linux](https://kernel.org), and its User-Mode port to ARM64, [linux-um-arm64](https://github.com/ProSteve123GH/linux-um-arm64) | GPL-2.0. A program of its own; its source is the commit named in `kernel/build.sh` plus `kernel/patches` |
| virglrenderer, the ROM's OpenGL on the phone's GPU | [virglrenderer](https://gitlab.freedesktop.org/virgl/virglrenderer) and [libepoxy](https://github.com/anholt/libepoxy) | MIT. Notices are in the APK, `assets/gpu-licenses.txt` |
| Turnip and Zink, the other driver for Adreno GPUs | [Mesa](https://gitlab.freedesktop.org/mesa/mesa), at the commit that Androi uses; `turnip/androgsi.patch` | MIT. Notices are in the APK, `assets/turnip-licenses.txt` |
| Share the log (`LogShare.java`, `LogProvider.java`) | Androi, adapted from [iDroid](https://github.com/tiann/iDroid) | GPL-3.0 |
| Inter, JetBrains Mono | Their project authors | SIL OFL 1.1, beside the fonts |
| Icons | Lucide | ISC, beside the icons |

The ROMs you import belong to their makers and keep their own licences.
