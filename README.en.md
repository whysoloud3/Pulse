# Pulse / Пульс

[Русский](README.md)

**Pulse** is a native Windows utility for viewing PC hardware specifications and live system activity in a single window. Its interface is currently in Russian.

![Mist interface in light mode](docs/screenshots/mist-light.webp)

## Features

- **CPU and GPU:** utilization, estimated CPU frequency, cores and logical processors, VRAM, temperature when supported sensors are available.
- **Memory and storage:** used and available RAM, drive capacity and activity.
- **Network:** current receive and transmit rates with automatic units; optional, manually initiated speed test.
- **System and devices:** Windows version and build, uptime, motherboard, displays, keyboards, mice and audio devices.
- **Charts:** approximately 30 seconds of history, with 0.5, 1, 2 or 5 second refresh intervals.
- **Appearance:** two layouts, Classic and Mist, with dark, light and system themes.
- **Convenience:** individual card copying, full system report, optional Windows startup and a low-overhead tray mode.

| Classic · light | Mist · dark settings |
| --- | --- |
| ![Classic dashboard](docs/screenshots/classic-light.webp) | ![Mist settings](docs/screenshots/mist-dark-settings.webp) |

## Getting started

1. Open **Releases** in this repository.
2. Download `Pulse.exe` from a release when a binary is available.
3. Run the application. No installer or administrator privileges are required for normal operation.

Target platform: Windows 11 x64. An OpenGL-capable graphics driver, Windows PowerShell and `curl.exe` are required.

## Measurement notes and privacy

- CPU temperature requires a locally running LibreHardwareMonitor or OpenHardwareMonitor sensor provider. NVIDIA temperature readings use NVML. Unavailable metrics are indicated rather than invented.
- Device names depend on the information provided by Windows and the hardware. The CPU frequency is an estimate. The selected GPU is the hardware adapter with the most dedicated memory.
- Network activity includes local traffic on the selected IPv4 adapter and is not the maximum bandwidth of your internet plan.
- The application does not initiate external network requests during normal monitoring. Only a manually started speed test contacts Cloudflare over HTTPS, downloading 20 MB and uploading 5 MB of zero bytes. The service sees your public IP address. The result is a single measurement, not a guaranteed connection speed.
- Reports are copied to the system clipboard only when requested. Clipboard synchronization is controlled by Windows.

[Detailed technical documentation (Russian)](docs/technical.ru.md)

## Build from source

Install stable Rust for `x86_64-pc-windows-msvc`, Visual Studio Build Tools with C++ and the Windows SDK. Run the following commands from the project root in a Windows terminal:

```powershell
cargo test --locked --release
cargo rustc --locked --release -- -C target-feature=+crt-static
```

The executable is produced at `target/release/Pulse.exe`.

Built with Rust, egui/eframe, sysinfo and Windows APIs.

## License

Project code is available under the [MIT License](LICENSE). Third-party dependencies and materials retain their respective license terms.

Author: **whysoloud3**.
