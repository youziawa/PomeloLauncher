<div align="center">

<img src="../src-tauri/app/icons/128x128@2x.png" alt="PomeloLauncher Logo" width="112" />

# PomeloLauncher

**A lightweight, clean, and full-featured Minecraft desktop launcher**

[简体中文](../README.md) · [English](README_en.md)

[![License: GPLv3](https://img.shields.io/badge/License-GPLv3-blue.svg)](../LICENSE)
[![Tauri](https://img.shields.io/badge/Tauri-2.x-24C8DB?logo=tauri&logoColor=white)](https://tauri.app/)
[![Rust](https://img.shields.io/badge/Rust-2021-orange?logo=rust)](https://www.rust-lang.org/)
[![React](https://img.shields.io/badge/React-18-61DAFB?logo=react&logoColor=black)](https://react.dev/)

</div>

---

## Overview

**PomeloLauncher** is an open-source Minecraft launcher built with **Tauri 2 + Rust + React**, implemented independently (clean-room) under the **GNU GPLv3** license.

All core launcher logic lives in a UI-agnostic Rust workspace, paired with a native WebView2 desktop shell packaged as a single standalone executable.

<div align="center">
  <img src="images/home.jpg" alt="PomeloLauncher Home Preview" width="880" />
</div>

## Features

- **Multi-Directory & 3-Tier Isolation**: Manage multiple `.minecraft` directories in-place while sharing common `versions/`, `libraries/`, and `assets/`. Each instance supports *Unisolated*, *Saves-only*, or *Fully Isolated* modes.
- **Full Mod Loader Support**: Supports Vanilla, Fabric, Quilt, Forge, and NeoForge installation, loader switching, and dependency resolution.
- **Dual-Source Resource Center & Modpacks**: Search Modrinth and CurseForge with game version, loader, category, and sort filters; automatically detect local dependencies; install or import/export `.mrpack`, CurseForge `.zip`, and MultiMC modpacks.
- **Multi-Account & 3D Skin Preview**: Supports Microsoft accounts (tokens stored in OS Credential Manager), `authlib-injector` Yggdrasil servers (with drag-and-drop server addition), and offline accounts with `skinview3d` preview.
- **Smart Memory & Java Runtime Management**: Dynamically recommends JVM memory based on system RAM and mod count; scans local Java installations and downloads Mojang / Foojay runtimes automatically.
- **Concurrent Downloader & Crash Diagnostics**: Multi-part ranged downloads, mirror rewriting, HTTP/SOCKS5 proxy support, per-task pause/resume/cancel, and TOML-based crash diagnosis with sanitized help bundle export.
- **Localization & Customization**: Built-in Simplified Chinese, Traditional Chinese, and English UI with customizable wallpapers.

## Building from Source

### Prerequisites

- [Node.js](https://nodejs.org/) & [pnpm](https://pnpm.io/)
- [Rust toolchain](https://rustup.rs/) (`stable-x86_64-pc-windows-msvc` for Windows single-file release)

### Steps

```powershell
# 1. Build frontend assets
pnpm --dir ui install
pnpm --dir ui typecheck
pnpm --dir ui build

# 2. Run Rust workspace tests & build CLI
cargo test --manifest-path src-tauri/Cargo.toml --workspace
cargo build --release --manifest-path src-tauri/Cargo.toml -p pomelo-cli

# 3. Build Windows standalone desktop executable (MSVC)
cargo +stable-x86_64-pc-windows-msvc build --release --manifest-path src-tauri/app/Cargo.toml
```

The compiled executable will be at `src-tauri/app/target/release/pomelo-launcher.exe`.

## Repository Structure

```text
PomeloLauncher/
├── .github/                      # Issue templates & GitHub Actions CI workflows
├── docs/                         # Multilingual documentation
├── rules/
│   └── crash/default.toml        # External TOML crash diagnosis rules
├── src-tauri/
│   ├── crates/
│   │   ├── pomelo-core/          # UI-agnostic core library
│   │   ├── pomelo-downloader/    # Concurrent ranged downloader & integrity checks
│   │   └── pomelo-cli/           # CLI tool (java / versions / install / launch / info)
│   └── app/                      # Tauri 2 desktop shell & icons
├── ui/                           # React 18 + TypeScript + Vite frontend
├── LICENSE                       # GNU GPL-3.0-only License
└── README.md
```

## License

Licensed under the [GNU General Public License v3.0 (GPL-3.0-only)](../LICENSE).
