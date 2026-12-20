<div align="center">

<img src="../apps/desktop/icons/128x128@2x.png" alt="PomeloLauncher Logo" width="112" />

# PomeloLauncher

**A lightweight, clean, and full-featured Minecraft desktop launcher**

[简体中文](../README.md) · [English](README_en.md)

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](../LICENSE)
[![Co-authored](https://img.shields.io/badge/Built%20with-youziawa%20%26%20Gemini-8E75B2?logo=googlegemini&logoColor=white)](https://github.com/youziawa/PomeloLauncher)
[![Tauri](https://img.shields.io/badge/Tauri-2.x-24C8DB?logo=tauri&logoColor=white)](https://tauri.app/)
[![Rust](https://img.shields.io/badge/Rust-2021-orange?logo=rust)](https://www.rust-lang.org/)
[![React](https://img.shields.io/badge/React-18-61DAFB?logo=react&logoColor=black)](https://react.dev/)

</div>

---

## Overview

**PomeloLauncher** is an open-source Minecraft launcher co-created by **youziawa** and **Gemini**, built with **Tauri 2 + Rust + React** and implemented independently (clean-room) under the **MIT** license.

All core launcher logic lives in a UI-agnostic Rust workspace, paired with a native WebView2 desktop shell packaged as a single standalone executable.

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
pnpm --dir apps/frontend install
pnpm --dir apps/frontend typecheck
pnpm --dir apps/frontend build

# 2. Run Rust workspace tests & build CLI
cargo test --workspace
cargo build --release -p pomelo-cli

# 3. Build Windows standalone desktop executable (MSVC)
cargo +stable-x86_64-pc-windows-msvc build --release --manifest-path apps/desktop/Cargo.toml
```

The compiled executable will be at `apps/desktop/target/release/pomelo-launcher.exe`.

## Repository Structure

```text
PomeloLauncher/
├── .github/                      # Issue templates & GitHub Actions CI workflows
├── apps/
│   ├── desktop/                  # Tauri 2 desktop shell & icons
│   └── frontend/                 # React 18 + TypeScript + Vite frontend
├── crates/
│   ├── pomelo-core/              # UI-agnostic core library & crash diagnosis rules
│   ├── pomelo-downloader/        # Concurrent ranged downloader & integrity checks
│   └── pomelo-cli/               # CLI tool (java / versions / install / launch / info)
├── docs/                         # Multilingual documentation
├── Cargo.toml                    # Root Rust workspace manifest
├── LICENSE                       # MIT License
└── README.md
```

## Versioning & License

PomeloLauncher follows SemVer 2.0.0; see [Versioning & Release Policy](VERSIONING.md) for details.

Co-created by **youziawa** and **Gemini**. Licensed under the [MIT License](../LICENSE).

---

## Support & Sponsorship

This project is completely open-source and free to use. If you find **PomeloLauncher** helpful, you are welcome to support its ongoing development and maintenance through voluntary sponsorship on Afdian:

[![Sponsor on Afdian](https://img.shields.io/badge/Afdian-Sponsor-946CE6?style=for-the-badge)](https://ifdian.net/a/youziawa)
