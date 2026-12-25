# keymouse

A lightweight, native settings app for keyboards and mice. It replaces separate vendor utilities with one small program that stores settings on the device and leaves nothing running when closed.

> **Status: early development.** One mouse is supported on Windows. Keyboard support is next.

## Features

- **DPI:** up to six stages, from 50 to 30,000 in steps of 50
- **Buttons:** mouse, media, browser and DPI actions, or any key combination
- **Performance:** polling rate, debounce, sleep timers, angle snapping and ripple control
- **Live monitor:** measured polling rate graph, hand speed, button presses and scroll wheel notches
- **Device status:** battery level, charging state and connection type
- **Command line:** read, change, back up and restore settings with `km`

## Supported devices

| Device | Connection | Status |
|---|---|---|
| VortexSeries IGNIX F5V2 | USB cable | Working. DPI and polling rate writes verified on hardware; other settings still being tested |
| VortexSeries IGNIX F5V2 | 2.4 GHz receiver | Connects and reads settings; writes not yet verified |
| VortexSeries MONO 65 | USB cable | Planned |

## Resource use

Measured on one Windows 11 PC with an IGNIX F5V2 connected:

| | keymouse | IGNIX V2 1.0.0 |
|---|---|---|
| Private memory | 5.9 MB | 142.7 MB |
| Processes | 1 | 4 |

## Building from source

Requirements: Windows and [Rust](https://rustup.rs). The repository selects the GNU toolchain, so the Visual Studio C++ tools are not needed.

```sh
cargo build --release -p gui -p km
```

This creates `target/release/gui.exe` (the app) and `target/release/km.exe` (the command-line tool). The first build takes several minutes.

Run the tests with:

```sh
cargo test
```

## Usage

Close the vendor's app first, connect the device, and start `gui.exe`. Changes are sent only when you select **Apply**.

Command line:

```sh
km get                  # show current settings
km backup > mouse.txt   # save raw settings
km restore mouse.txt    # write them back
km rate 1000            # set the polling rate in Hz
km dpi 1 800            # set DPI stage 1 to 800
```

Make a backup before changing anything for the first time.

## Safety

- Values are validated before anything is sent.
- Every write must be acknowledged by the device, and is then read back and compared.
- Data the project does not understand is preserved.
- A button layout without a left click is refused.
- Firmware updates are out of scope.

## Project structure

| Path | Purpose |
|---|---|
| `crates/core` | Shared types and HID access |
| `crates/drivers` | Device protocols |
| `crates/cli` | The `km` command-line tool |
| `crates/gui` | Desktop app, built with [Slint](https://slint.dev) |
| `docs/protocols` | Protocol documentation |

## Roadmap

1. Complete hardware testing of the IGNIX F5V2
2. MONO 65 key remapping and lighting
3. More device families, including VIA-compatible keyboards
4. Linux and macOS support
5. Macros and per-application profiles

## License

No license has been chosen yet.

## Disclaimer

This is an independent project. It is not affiliated with or endorsed by VortexSeries or any other manufacturer. Product names belong to their respective owners and are used only to identify compatible hardware. Use it at your own risk.
