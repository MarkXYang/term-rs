# term-s (Rust)

A super simple serial terminal — a Rust reimplementation of [terminal-s](https://github.com/MarkXYang/terminal-s).

## Features

- 🔍 Auto-detects available serial ports
- 📋 Lists all ports with USB metadata (VID, PID, manufacturer, product name)
- ⚡ Auto-selects if only one port is found
- 🎛️ Interactive baud rate selection with common presets
- 🖥️ Full duplex: simultaneous read/write via threads
- 🎨 Colored terminal UI via `crossterm`
- 🔑 Key bindings:
  - **Ctrl+]** — exit
  - **Ctrl+C** — send `^C` to device
  - **Enter** — send `\r\n`
  - **Backspace** — send BS (0x08)

## Install

### Prerequisites

- [Rust toolchain](https://rustup.rs/) (stable, 1.70+)
- On Linux: `libudev-dev` for serial port support

```bash
# Ubuntu/Debian
sudo apt install libudev-dev

# Fedora/RHEL
sudo dnf install systemd-devel
```

### Build & Run

```bash
git clone <this-repo>
cd terminal-s
cargo run --release
```

Or install globally:

```bash
cargo install --path .
terminal-s
```

## Usage

1. Launch `terminal-s`
2. If multiple ports are found, select one by number
3. Select baud rate (press Enter for default 115200)
4. Start communicating — type commands, see responses
5. Press **Ctrl+]** to exit

## Dependencies

| Crate        | Purpose                              |
|--------------|--------------------------------------|
| `serialport` | Cross-platform serial port I/O       |
| `crossterm`  | Raw mode keyboard input + colors     |
| `anyhow`     | Ergonomic error handling             |

## Cross-platform

Works on Linux, macOS, and Windows (no changes needed).
