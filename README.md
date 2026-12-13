# apphub

A lightweight Rust (`ratatui` + `crossterm`) terminal app hub for Fedora Linux.

Manage running processes (grouped by RAM with friendly Flatpak names), installed Flatpaks, and user-installed RPMs from one fast TUI — works both in translucent terminals (Kitty / Noctalia style) and over a bare `Ctrl+Alt+F3` TTY.

## Features

- **Running tab (`1`)**
  - Reads `/proc` directly in Rust (zero `ps`/`awk` forks)
  - Groups subprocesses by app with total summed RAM and live refresh
  - Resolves running Flatpaks and their child processes to friendly app names (`flatpak kill` on close)
  - Categorized Nerd Font icons (Flatpak, Docker/Podman, Node/JS, Python, Shells/Terminals, Browsers, Audio/Media, Fedora/RPM)
  - Red `⚠` badges on core desktop/session processes with a 5-second countdown safety bar
- **Flatpak tab (`2`)**
  - Background-preloaded list of installed Flatpaks (sorted alphabetically)
  - Clean structured details card (`App ID`, `Version`, `Size`, `Scope`, `Origin`, `Branch`, `Arch`)
  - In-app uninstall confirmation using polkit
- **RPM tab (`3`)**
  - Background-preloaded list of `--userinstalled` RPMs via `dnf -C repoquery`
  - Clean structured details card (human-readable sizes, summary, version, license, description)
  - Two-step removal flow: focused warning popup with 5-second countdown bar for core packages, then full-screen DNF-colored review screen with per-package `⚠` tags
  - Uses `pkexec dnf remove -y` so authentication happens via polkit popup without dropping to the raw terminal
- **Responsive layout:** stacks vertically when narrow (half-screen tiling split) and side-by-side when wide.
- **Live search:** filter with `/`; `↑`/`↓` navigation works while typing. Clears automatically on tab switch and after uninstall.

## Controls

| Key / Input | Action |
| :--- | :--- |
| `1` / `2` / `3`, `Tab`, `←` `→`, click | Switch tabs (`Running` / `Flatpak` / `RPM`) |
| `↑` `↓` / `PageUp` `PageDown` / scroll | Move selection |
| `/` | Live search (`Enter` keeps filter, `Esc` clears) |
| `k` / `K` | Kill / force kill (`-9`) selected app group (`Running` tab) |
| `u` / `d` | Uninstall Flatpak or remove RPM |
| `r` | Refresh current tab |
| `q` / `Esc` | Quit |

## Build & Install

Requirements: Rust toolchain (`cargo`), `flatpak`, `dnf` (Fedora), `pkexec` (polkit), and a Nerd Font for category glyphs.

```bash
cargo build --release
install -Dm755 target/release/apphub ~/.local/bin/apphub
```
