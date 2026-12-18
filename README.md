<div align="center">

<img src="apps/desktop/icons/128x128@2x.png" alt="PomeloLauncher Logo" width="112" />

# PomeloLauncher（柚子启动器）

**轻盈、便携、纯粹的 Clean-room 开源 Minecraft 桌面启动器**

[简体中文](README.md) · [English](docs/README_en.md)

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Co-authored](https://img.shields.io/badge/Built%20with-youziawa%20%26%20Gemini-8E75B2?logo=googlegemini&logoColor=white)](https://github.com/youziawa/PomeloLauncher)
[![Tauri](https://img.shields.io/badge/Tauri-2.x-24C8DB?logo=tauri&logoColor=white)](https://tauri.app/)
[![Rust](https://img.shields.io/badge/Rust-2021-orange?logo=rust)](https://www.rust-lang.org/)
[![React](https://img.shields.io/badge/React-18-61DAFB?logo=react&logoColor=black)](https://react.dev/)

</div>

---

## 简介

**PomeloLauncher（柚子启动器）** 是由 **youziawa** 与 **Gemini** 共同设计并开发完成的开源 Minecraft 启动器，遵循 **MIT** 协议、采用 **Clean-room** 独立实现。基于 **Tauri 2 + Rust + React 18** 构建，Windows 下编译为 **约 7.4 MB 的单个便携可执行文件**，兼具原生性能、低内存占用与清新的 **Pomelo Garden** 视觉风格。

---

## 核心优势

- **单文件便携与原生体验**：借助 Tauri 2 与系统原生 WebView2（MSVC 静态链接 `WebView2LoaderStatic` 并内嵌前端资源），无需额外运行时或 DLL，双击即可在同级 `.minecraft` 目录就地运行。
- **标准目录与灵活版本隔离**：遵循标准 `.minecraft/versions/<id>/` 布局，公共 `libraries`/`assets` 全局复用；支持全局/独立配置切换及「不隔离 / 仅隔离存档 / 完全隔离 / 自定义目录」模式，方便多目录管理与迁移。
- **全加载器与整合包闭环**：支持 Vanilla、Fabric、Quilt、Forge、NeoForge 安装与换装；整合 Modrinth 与 CurseForge 双源检索，支持启动前前置模组检测、一键启用及整合包在线差量更新（自动保留存档与配置）。
- **高并发可控下载引擎**：自研 Rust 下载器支持官方源与镜像重写、多线程分片流式下载、断点续传、HTTP/SOCKS5 代理、哈希与归档完整性校验，以及单任务级暂停、恢复与取消。
- **账户安全、3D 皮肤与诊断**：Microsoft 令牌加密托管于 Windows 凭据管理器，支持 `authlib-injector` 外置皮肤站与离线模式；内置 3D 皮肤/披风管理、Azul ZuluJDK 一键下载、微软登录网络自诊断，以及基于外置 TOML 规则的崩溃自动诊断与脱敏求助包导出。
- **双通道热更新与多语言**：支持 GitHub Releases `stable` / `beta` 双通道自动更新与校验替换，内置简体中文、繁體中文、English 三语切换与自定义壁纸。

---

## 核心架构

项目采用 **「前端展示层 — Tauri 薄壳层 — 纯 Rust 核心工作区」** 三层解耦设计：

- **前端展示层 (`apps/frontend`)**：基于 React 18 + TypeScript + Vite，按 `api` / `components` / `pages` / `store` / `utils` 清晰分层，所有系统调用统一收敛于 `api/desktop.ts` IPC 入口。
- **桌面壳层 (`apps/desktop`)**：极薄的 Tauri 2 宿主壳，仅负责窗口控制、原生文件对话框、Windows 凭据管理器对接及命令路由，核心逻辑零侵入。
- **纯 Rust 核心工作区 (`crates/`)**：
  - `pomelo-core`：无 UI 依赖的核心业务库，按 `auth`、`minecraft`、`instance`、`resources`、`runtime`、`diagnostics` 领域划分模块，拥有 **87 项工作区单元测试**保障。
  - `pomelo-downloader`：独立的异步并发下载与校验引擎。
  - `pomelo-cli`：与桌面端同源的无界面命令行工具，可脱离桌面独立完成安装与启动。
- **外置规则与标准存储**：崩溃诊断规则独立存放于 `crates/pomelo-core/assets/crash-rules.toml`，游戏数据严格落盘于标准 `.minecraft` 目录结构。

---

## 技术栈

| 领域 | 技术选型 |
| --- | --- |
| **桌面框架** | Tauri 2 (`custom-protocol`) · Windows WebView2 (MSVC 静态链接) |
| **核心后端** | Rust 2021 · Tokio · Reqwest (`rustls-tls`, `socks`) · Serde · Zip · SHA-1/SHA-256 |
| **前端界面** | React 18 · TypeScript 5.6 · Vite 5 · `skinview3d` |
| **工程与发布** | pnpm · Cargo 双 Workspace · GitHub Actions (CI & 自动 Release) |

---

## 下载与使用

前往 [GitHub Releases](https://github.com/youziawa/PomeloLauncher/releases) 下载 `pomelo-launcher-windows-x64.exe`（需系统已安装 Microsoft Edge WebView2 运行时），放入独立文件夹后双击即可使用。

---

## 从源码构建

需要 **Node.js (20+) / pnpm (9+)** 与 **Rust 工具链**（构建 Windows 单文件桌面端需安装 `stable-x86_64-pc-windows-msvc`）。

```powershell
# 1. 构建前端
pnpm --dir apps/frontend install
pnpm --dir apps/frontend typecheck
pnpm --dir apps/frontend build

# 2. 运行核心测试与构建 CLI
cargo test --workspace
cargo build --release -p pomelo-cli

# 3. 构建桌面端单文件（Windows MSVC）
cargo +stable-x86_64-pc-windows-msvc build --release --manifest-path apps/desktop/Cargo.toml
```

桌面端产物位于 `apps/desktop/target/release/pomelo-launcher.exe`。

---

## 仓库结构

```text
PomeloLauncher/
├── .github/workflows/            # CI 检查与 Tag 自动发布工作流
├── apps/
│   ├── desktop/                  # Tauri 2 桌面应用外壳（MSVC 单文件发布）
│   └── frontend/                 # React 18 + TypeScript + Vite 前端工程
├── crates/
│   ├── pomelo-core/              # 无 UI 核心库（按领域分层 + 内置崩溃规则集）
│   ├── pomelo-downloader/        # 并发下载与校验引擎
│   └── pomelo-cli/               # 同源命令行工具
├── docs/                         # 多语言文档
├── Cargo.toml                    # 顶层 Rust 工作区清单
└── LICENSE                       # MIT License
```

---

## 参与贡献与开源协议

欢迎通过 [Issues](https://github.com/youziawa/PomeloLauncher/issues) 反馈问题（请尽量附带运行目录下的 `logs/launcher.log` 与 `logs/latest.log`）。提交 PR 前请确保 `pnpm --dir apps/frontend typecheck`、`pnpm --dir apps/frontend build` 与 `cargo test --workspace` 全部通过；版本号与发版流程详见 [版本号与发布规范](docs/VERSIONING.md)。

本项目由 **youziawa** 与 **Gemini** 共同完成，基于 [MIT License](LICENSE) 开源，严格遵循 Clean-room 独立实现规范。

---

## 赞助支持

本项目完全开源，您可以免费下载并使用全部功能。如果您觉得 **PomeloLauncher** 好用，欢迎通过爱发电进行无偿赞助，支持项目的持续迭代与维护：

[![爱发电赞助支持](https://img.shields.io/badge/%E7%88%B1%E5%8F%91%E7%94%B5-%E6%97%A0%E5%81%BF%E8%B5%9E%E8%B5%A0-946CE6?style=for-the-badge)](https://ifdian.net/a/youziawa)
