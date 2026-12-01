<div align="center">

<img src="src-tauri/app/icons/128x128@2x.png" alt="PomeloLauncher Logo" width="112" />

# PomeloLauncher（柚子启动器）

**功能全面、体积轻盈、清新易用的跨平台 Minecraft 桌面启动器**

[简体中文](README.md) · [English](docs/README_en.md)

[![License: GPLv3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)
[![Tauri](https://img.shields.io/badge/Tauri-2.x-24C8DB?logo=tauri&logoColor=white)](https://tauri.app/)
[![Rust](https://img.shields.io/badge/Rust-2021-orange?logo=rust)](https://www.rust-lang.org/)
[![React](https://img.shields.io/badge/React-18-61DAFB?logo=react&logoColor=black)](https://react.dev/)

</div>

---

## 简介

**PomeloLauncher（柚子启动器）** 是一款基于 **Tauri 2 + Rust + React** 构建的开源 Minecraft 启动器，采用 Clean-room 独立实现并以 **GNU GPLv3** 协议开源。

核心后端逻辑沉淀在纯 Rust 工作区中，桌面端基于系统原生 WebView2 构建单文件发布包，兼顾轻量体积、启动速度与现代化的视觉体验。

## 核心特性

- **多目录与三档版本隔离**：支持同时管理多个 `.minecraft` 目录，公共版本/库/资源共用一份；实例支持「不隔离 / 仅隔离存档 / 完全隔离」三档模式，兼容标准 `.minecraft/versions/<id>/` 布局。
- **全加载器支持**：支持原版（Vanilla）、Fabric、Quilt、Forge、NeoForge 的版本列表拉取、官方安装器执行、在线更换加载器与依赖补全。
- **双源资源中心与整合包**：内置 Modrinth 与 CurseForge 搜索，支持游戏版本/加载器/分类/排序多维筛选、前置模组自动检测与跳过重复安装，以及 Modrinth `.mrpack`、CurseForge `.zip`、MultiMC 整合包一键安装/导入导出。
- **多账户与 3D 皮肤预览**：支持 Microsoft 正版登录（系统凭据管理器安全保存令牌）、`authlib-injector` 外置皮肤站（支持拖拽添加）与离线账户，内置基于 `skinview3d` 的 3D 皮肤预览。
- **智能内存与 Java 管理**：支持自动检测系统物理内存并按模组规模动态推荐分配，支持本机 Java 扫描及 Mojang / Foojay 运行时自动下载。
- **并发下载与崩溃诊断**：支持官方源与镜像重写、多线程分片流式下载、HTTP/SOCKS5 代理、单任务暂停/恢复/取消；异常退出时基于外置 TOML 规则引擎自动诊断并支持一键导出脱敏求助包。
- **多语言与个性化**：内置简体中文、繁體中文、English 三语切换，支持内置像素柚园壁纸与自定义图片/文件夹轮播壁纸。

## 下载与使用

- 前往 GitHub Releases 下载最新版本（Windows 单文件可执行程序 `pomelo-launcher.exe`，需系统已安装 Microsoft Edge WebView2 运行时）。
- 双击即可运行，默认在程序同级目录创建并使用 `.minecraft` 文件夹。

## 从源码构建

### 环境要求

- [Node.js](https://nodejs.org/) & [pnpm](https://pnpm.io/)
- [Rust 工具链](https://rustup.rs/)（Windows 桌面端单文件发布需安装 `stable-x86_64-pc-windows-msvc`）

### 1. 构建前端资源

```powershell
pnpm --dir ui install
pnpm --dir ui typecheck
pnpm --dir ui build
```

### 2. 运行 Rust 核心测试与构建 CLI

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --workspace
cargo build --release --manifest-path src-tauri/Cargo.toml -p pomelo-cli
```

### 3. 构建桌面端可执行文件（Windows MSVC）

```powershell
cargo +stable-x86_64-pc-windows-msvc build --release --manifest-path src-tauri/app/Cargo.toml
```

构建产物位于 `src-tauri/app/target/release/pomelo-launcher.exe`（静态链接 `WebView2Loader` 并内嵌 `ui/dist` 前端资源）。

## 仓库结构

```text
PomeloLauncher/
├── .github/                      # Issue 模板与 GitHub Actions CI 工作流
├── docs/                         # 多语言文档
├── rules/
│   └── crash/default.toml        # 外置游戏崩溃诊断规则集
├── src-tauri/
│   ├── crates/
│   │   ├── pomelo-core/          # 无 UI 核心库（版本/加载器/Java/账户/实例/资源/启动）
│   │   ├── pomelo-downloader/    # 并发分片下载器、镜像重写、SHA-1 与归档校验
│   │   └── pomelo-cli/           # 命令行工具（java / versions / install / launch / info）
│   └── app/                      # Tauri 2 桌面应用外壳与图标资源
├── ui/                           # React 18 + TypeScript + Vite 前端源码
├── LICENSE                       # GNU GPL-3.0-only 许可证
└── README.md
```

## 参与贡献

欢迎通过 [Issues](https://github.com/youziawa/PomeloLauncher/issues) 反馈 Bug 或提出功能建议。提交 Bug 报告时，请尽量附上复现步骤以及程序目录下的 `logs/launcher.log` 与 `logs/latest.log`。

提交 Pull Request 前，请确保通过以下检查：

1. `pnpm --dir ui typecheck` 与 `pnpm --dir ui build` 无错误；
2. `cargo test --manifest-path src-tauri/Cargo.toml --workspace` 全部通过；
3. 严格遵守 GPL-3.0-only 开源许可与 Clean-room 实现规范，不引入不兼容许可的第三方代码。

## 开源许可

本项目基于 [GNU General Public License v3.0 (GPL-3.0-only)](LICENSE) 开源。
