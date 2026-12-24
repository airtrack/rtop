# rtop

A native macOS system monitor and task manager built with Rust and [`gpui-kit`](https://gpui-kit.com).

## Features

- **macOS Dashboard Card & Split-Pane UI**: Collapsible sidebar, multi-tab workspace (`Overview`, `CPU`, `Memory`, `GPU & Power`, `Processes`, `Storage & Net`), native macOS top-level menu bar, and persisted preferences (`~/Library/Application Support/rtop/settings.conf`).
- **Themes & Bilingual UI (EN / 中文)**: Auto-detects system language and appearance, supports one-click English/Chinese switching (`Cmd+L`), and includes curated presets (`Native`, `Tokyo Night`, `Dracula`, `Nord`, `Catppuccin` via `Cmd+T`).
- **Menu Bar Monitor & Auto-Hide Dock**: Renders a Retina `@2x` macOS Menu Bar status item with a 5-bar live CPU histogram, vertical Memory proportion gauge, percentages, and a bilingual quick-launch dropdown. Closing the window hides the Dock icon and switches to lightweight Menu Bar sampling until reopened.
- **Low-Power Background Throttling**: Automatically scales sampling down to 4s (`Eco` mode) when unfocused, and skips full process enumeration when all windows are closed.
- **Native macOS & Apple Silicon Telemetry (No `sudo` Required)**:
  - **Memory**: Activity Monitor-compatible breakdown via Mach `host_statistics64` (Active, Wired, Compressed, Cached, Swap) plus kernel memory pressure level (`kern.memorystatus_vm_pressure_level`).
  - **Apple Silicon GPU, Power & Clocks**: Zero-`sudo` `IOReport` energy and residency channels (`Energy Model`, `CPU Stats`, `GPU Stats`), `IOKit` `pmgr` DVFS frequency tables (E-Cluster / P-Cluster / GPU clocks), and `IOAccelerator` GPU utilization & memory stats.
  - **Thermals, Fans & Battery**: `IOHIDEventSystem` + `AppleSMC` thermal sensors, `AppleSMC` board power (`PSTR`) & fan speeds (`FNum`/`F0Ac`), and `AppleSmartBattery` health/cycles/adapter telemetry.
  - **Processes**: Per-process physical footprint (`ri_phys_footprint`), thread counts (`PROC_PIDTASKINFO`), executable path (`proc_pidpath`), open file descriptor counts and active TCP/UDP ports (`PROC_PIDLISTFDS` / `PROC_PIDFDSOCKETINFO`), live disk R/W rates, virtualized flat/tree view, resizable Process Inspector, and `SIGTERM` / `SIGKILL` controls.

## Keyboard Shortcuts

- `Cmd+N`: Open / focus main window (clicking the Dock icon also reopens the window after closing)
- `Cmd+1` .. `Cmd+6`: Open / focus tabs (`Overview`, `CPU`, `Memory`, `GPU & Power`, `Processes`, `Storage & Net`)
- `Cmd+W`: Close active tab
- `Cmd+B`: Toggle sidebar
- `Cmd+L`: Switch language (`EN` / `中文`)
- `Cmd+T`: Cycle color theme preset
- `Cmd+Shift+D`: Toggle dark / light mode
- `Cmd+.`: Pause / resume telemetry sampling
- `Cmd+Q`: Quit

## Run & Package

```bash
# Run directly in release mode
cargo run --release

# Build standalone macOS application bundle (dist/rtop.app)
./scripts/bundle-macos.sh
open dist/rtop.app
```
