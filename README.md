# Win Island

**A ColorOS 17 Luminous Dynamic Island for Windows 10/11** — built in pure Rust with `tiny-skia`, `fontdue`, and `windows-rs`.  
*by [Gradient Labs.](https://gradientlabs-page.vercel.app/)* · Version `v0.1.0`

[![Version](https://img.shields.io/badge/version-v0.1.0-60a5fa?style=for-the-badge)](https://github.com/userprivateltd-collab/win-island)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%2F%2011-0078d4?style=for-the-badge)](https://github.com/userprivateltd-collab/win-island)
[![Rust](https://img.shields.io/badge/built%20with-Rust-f97316?style=for-the-badge)](https://www.rust-lang.org/)
[![Gradient Labs](https://img.shields.io/badge/by-Gradient%20Labs.-a78bfa?style=for-the-badge)](https://gradientlabs-page.vercel.app/)

---

## Visual Showcase

| Collapsed Pill & Unseen Alert Bubble | Expanded Media & Comet Timeline |
| :---: | :---: |
| ![Collapsed Island](assets/screenshots/collapsed-island.png) | ![Expanded Media](assets/screenshots/expanded-media.png) |

| iOS-Style Stacked Notification Deck | Live Control Panel (Appearance) |
| :---: | :---: |
| ![iOS Notification Cards](assets/screenshots/ios-notifications.png) | ![Control Panel Appearance](assets/screenshots/control-panel-appearance.png) |

<p align="center">
  <img src="assets/screenshots/control-panel-about.png" alt="Control Panel About" width="640" />
</p>

---

## Features

- **Luminous Liquid-Glass Physics**: Spring-animated pill with cursor spotlight tracking, click ripples, specular borders, and adaptive accent colors sampled live from playing album art.
- **Live Media Controls & Comet Timeline**:
  - Integrates with Windows Global System Media Transport Controls (Spotify, Brave, Chrome, Edge, VLC, etc.).
  - Interactive glowing comet progress bar for click-and-drag timestamp scrubbing.
  - Multi-source switcher badge with app icons when multiple media tabs/players are active.
  - Click the expanded album artwork to jump straight to / focus the source media application.
- **iOS-Style Stacked Notification Cards**:
  - Live toast banners at the top of the screen plus a detached unseen-count side bubble.
  - Clicking notifications unfolds separate floating rounded glass cards in a scrollable depth deck (wheel & drag-to-scroll inertia, click card to open its app, or dismiss individually / `Clear all`).
- **Audio Output Switcher & Scroll-Wheel Volume HUD**:
  - Switch Windows playback devices (`WASAPI`) directly from the expanded drawer and adjust volume with mouse-wheel scrolling anywhere over the pill.
- **7-Tab Control Panel & Welcome Guide**:
  - Live-synced configuration (`General`, `Position & Size`, `Appearance`, `Behavior`, `Modules`, `System & Reset`, and `About`) with Per-Monitor V2 HiDPI crispness and Start Menu / Taskbar support.
- **Standalone Windows Installer**:
  - Includes a self-contained Rust installer ([win_island_setup.exe](win_island_setup.exe)) with Start Menu shortcuts, optional auto-start, and Windows Apps & Features uninstaller registration.

---

## Quick Start

### Option 1: Run the Installer
Download or run [`win_island_setup.exe`](win_island_setup.exe) from the repository root to install Win Island to `%LOCALAPPDATA%\Programs\WinIsland` with Start Menu and Desktop shortcuts.

### Option 2: Build from Source
Requirements: Rust toolchain (`cargo`), Windows 10/11, and `windres` (GNU/MinGW resource compiler, optional for embedding `.ico` resources).

```powershell
# Build Win Island only
cargo build --release

# Or build both win_island.exe and win_island_setup.exe
powershell -ExecutionPolicy Bypass -File .\build_setup.ps1
```

---

## Installer Return Codes

`win_island_setup.exe` returns standard Windows exit codes:

| Return Code | Meaning |
| --- | --- |
| `0` | Success (installation or uninstallation completed cleanly, or window closed normally) |
| `1` / Non-zero `HRESULT` | Failure (file I/O, permission, or Windows API error during setup) |

---

## Privacy Policy

Win Island runs locally on-device with zero telemetry or data collection. Read the full [Privacy Policy](PRIVACY.md).

---

## Creator & Links

- **Website**: [by Gradient Labs.](https://gradientlabs-page.vercel.app/)
- **Instagram**: [@gradient.ue](https://www.instagram.com/gradient.ue?fqnt=OGJsejN1anZlajBk)

---

<p align="center">
  <sub>Signed · Win Island v0.1.0 · by Gradient Labs.</sub>
</p>
