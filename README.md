<div align="center">

<img src="src-tauri/app/icons/128x128@2x.png" alt="PomeloLauncher Logo" width="112" />

# PomeloLauncher（柚子启动器）

**基于 Tauri 2 + Rust + React 18 的 Clean-room 开源 Minecraft 桌面启动器**

[简体中文](README.md) · [English](docs/README_en.md)

[![License: GPLv3](https://img.shields.io/badge/License-GPL--3.0--only-blue.svg)](LICENSE)
[![Tauri](https://img.shields.io/badge/Tauri-2.x-24C8DB?logo=tauri&logoColor=white)](https://tauri.app/)
[![Rust](https://img.shields.io/badge/Rust-2021-orange?logo=rust)](https://www.rust-lang.org/)
[![React](https://img.shields.io/badge/React-18-61DAFB?logo=react&logoColor=black)](https://react.dev/)
[![TypeScript](https://img.shields.io/badge/TypeScript-5.6-3178C6?logo=typescript&logoColor=white)](https://www.typescriptlang.org/)

</div>

---

## 简介

**PomeloLauncher（柚子启动器）** 是一款遵循 **GNU GPL-3.0-only** 协议、采用 **Clean-room** 独立实现的现代 Minecraft 桌面启动器。

与传统将大量逻辑耦合在 UI 层或依赖重型运行时（JVM / Electron）的启动器不同，PomeloLauncher 将全部核心能力沉淀于**零 UI 依赖的纯 Rust 核心工作区**，桌面端借助 **Tauri 2 + 系统原生 WebView2** 静态链接构建，Windows 发布版仅为 **单个便携可执行文件（约 22 MB）**，兼顾原生级性能、可控的内存占用与清新的 **Pomelo Garden** 视觉体验。

<div align="center">
  <img src="docs/images/home.jpg" alt="PomeloLauncher 首页预览" width="880" />
</div>

---

## 核心优势

### 1. 极致轻盈 · 单文件便携发布
- **系统原生渲染**：基于 Tauri 2，Windows MSVC 发布构建静态链接 `WebView2LoaderStatic` 并通过 `custom-protocol` 内嵌前端构建产物，无需附带庞大的 Chromium 浏览器内核或额外 DLL。
- **开箱即用**：双击 `pomelo-launcher.exe` 即可运行，默认就地管理同级 `.minecraft` 目录，不污染系统环境。

### 2. 薄壳厚核 · 可脱离桌面独立测试与复用
- **纯 Rust 核心库 (`pomelo-core`)**：版本解析、加载器链合并、实例隔离、账户鉴权、启动流水线、内容管理、崩溃诊断与自动更新全部封装在无 UI 依赖的 crate 中，核心工作区拥有 **87 项单元测试**覆盖。
- **同源命令行工具 (`pomelo-cli`)**：与桌面端共享同一套 `pomelo-core` 与 `pomelo-downloader`，支持通过命令行直接完成 Java 探测、版本查询、实例安装与游戏启动。

### 3. 标准目录布局与精细化版本隔离
- **标准目录互通**：严格遵循 `.minecraft/versions/<id>/` 自包含版本结构，公共 `libraries` 与 `assets` 全局共享不冗余，可无缝挂载、并发扫描及跨目录迁移现有游戏文件夹。
- **全局与独立作用域**：支持「跟随全局游戏设置 / 启用版本特定设置」灵活切换；提供「不隔离 / 仅隔离存档（基于目录联接共享模组等资源）/ 完全隔离 / 自定义目录」隔离方案。
- **全周期防错保护**：安装与重命名阶段内置合法性及重名校验；启动前自动执行**前置模组依赖检测**（支持 Fabric / Quilt / Forge / NeoForge 及 `META-INF/jars/`、`META-INF/jarjar/` 嵌套 JAR 识别，并可一键启用已禁用的前置模组）。

### 4. 高并发可控下载引擎 (`pomelo-downloader`)
- **多线程分片与断点续传**：大文件自动启用 Range 分片流式并发下载与 `.part` 安全续传，支持单任务级别的 **暂停 / 恢复 / 取消**（基于 `tokio::sync::watch` 无竞态控制，取消时自动清理子进程与残留临时文件）。
- **智能镜像重写与代理**：支持官方源与镜像源自动切换，自动重写 Mojang 元数据及 Fabric / Quilt / Forge / NeoForge Maven 下载地址；原生支持 HTTP / SOCKS5 代理。
- **多重完整性校验**：结合 `Content-Length`、SHA-1 / SHA-256 校验以及 ZIP 中央目录校验，杜绝无校验加载器 JAR 或残片损坏导致的启动闪退。

### 5. 全加载器闭环与整合包差量生态
- **五加载器全支持**：支持 Vanilla、Fabric、Quilt、Forge、NeoForge 安装及在线换装加载器；针对 Forge / NeoForge 官方安装器实现镜像预下载与双线程 `stdout/stderr` 实时排空，彻底避免 Windows 4 KB 管道阻塞死锁。
- **双源资源中心**：聚合 Modrinth 与 CurseForge 搜索（支持游戏版本、加载器、子分类与多维排序筛选，内置常用模组中英文词典），支持整合包一键安装与 **在线差量更新**（自动保护 `saves/`、`config/`、`options.txt` 等用户个人数据）。

### 6. 账户安全、3D 皮肤与自诊断体系
- **安全鉴权**：Microsoft 正版 OAuth2 令牌加密存入 **Windows 凭据管理器**（本地仅留占位符，不落盘明文）；支持 `authlib-injector` 外置皮肤站（拖拽添加）与离线账户，并支持**按实例记忆上次登录账号**。
- **正版皮肤与披风管理**：集成 `skinview3d` 实时 3D 渲染（精准区分 Classic / Slim 模型），支持在启动器内直接上传/重置正版皮肤与切换披风，内置 **4 节点微软登录网络自诊断**。
- **Java 管理与外置崩溃诊断**：支持本机 Java 静默探测、Mojang 运行时及 **Azul ZuluJDK（JDK/JRE）一键下载**、三段式物理内存可视化智能分配；异常退出时通过外置 TOML 规则引擎（`rules/crash/default.toml`）定位罪魁模组，支持一键禁用重试或导出脱敏求助包。

### 7. 双通道自动更新与多语言个性化
- **稳定/测试双通道热更新**：对接 GitHub Releases（`stable` / `beta`），并在 `api.github.com` 匿名限流时自动无缝回退至 `releases.atom`；下载后执行 PE 头与 `SHA256SUMS.txt` 校验，Windows 端支持自动替换重启与失败回滚。
- **多语言与主题壁纸**：支持简体中文、繁體中文、English 实时切换；内置像素柚园主题壁纸，支持本地自定义图片与文件夹随机轮播、模糊度与透明度调节。

---

## 核心架构

PomeloLauncher 采用 **「前端展示层 — Tauri 薄壳层 — 纯 Rust 核心工作区」** 三层解耦架构：

```mermaid
flowchart TB
    subgraph UI["前端展示层 (ui/ · React 18 + TypeScript + Vite)"]
        Pages["Pages & Overlays<br/>首页 / 实例 / 资源 / 下载 / 账户 / 设置 / 关于"]
        Store["全局状态管理 (store.tsx)<br/>多语 i18n · 皮肤 3D 渲染 · 下载/启动事件订阅"]
        IPC["唯一 IPC 入口 (desktop.ts)"]
        Pages --> Store --> IPC
    end

    subgraph Shell["桌面壳层 (src-tauri/app · Tauri 2 Windows MSVC)"]
        Main["命令路由与并发守卫 (main.rs)<br/>AppState · Installing/Launch 守卫 · 凭据管理器接口"]
        Protocol["custom-protocol 内嵌 ui/dist · WebView2LoaderStatic"]
    end

    subgraph Core["纯 Rust 核心工作区 (src-tauri/crates/)"]
        PomeloCore["pomelo-core (无 UI 核心库)<br/>版本/加载器 (meta · loaders · fabric)<br/>实例/目录 (instance · folders · export · config)<br/>启动/运行时 (launch · runtime · java · crash)<br/>账户/资源 (auth · yggdrasil · content · modrinth · curseforge · mrpack · packs)<br/>自更新 (updater)"]
        Downloader["pomelo-downloader<br/>镜像重写 · watch 暂停/取消<br/>Range 分片并发 · SHA-1/ZIP 校验"]
        CLI["pomelo-cli<br/>命令行接口 (java / versions / install / launch / info)"]
        PomeloCore --> Downloader
        CLI --> PomeloCore
    end

    subgraph Ext["外部规则与服务生态"]
        Rules["rules/crash/default.toml<br/>外置崩溃规则引擎"]
        Services["Mojang · BMCLAPI · Modrinth · CurseForge<br/>Azul Zulu API · GitHub Releases / Atom"]
        Storage[".minecraft 标准目录<br/>versions · libraries · assets · instances"]
    end

    IPC <-->|"Tauri invoke / event"| Main
    Main --> PomeloCore
    Main --> Downloader
    PomeloCore <--> Rules
    PomeloCore <--> Services
    PomeloCore <--> Storage
```

### 架构设计亮点
- **双 Workspace 隔离**：`src-tauri/Cargo.toml`（纯 Rust 核心与 CLI，可直接在任意环境快速运行 `cargo test`）与 `src-tauri/app/Cargo.toml`（Tauri 桌面壳，Windows 下专注 MSVC 静态单文件构建）相互独立，既保证核心测试秒级反馈，又避免平台 UI 依赖侵入核心逻辑。
- **唯一前端 IPC 边界**：前端所有桌面能力严格收敛在 `ui/src/desktop.ts`，无浏览器 Mock 分支或未落盘占位状态，所有状态变更真实落盘至配置文件与 `.minecraft` 目录。
- **外置规则驱动**：崩溃诊断规则独立存放于 `rules/crash/default.toml`，无需重新编译核心代码即可扩展诊断规则集。

---

## 技术栈一览

| 层级 | 核心技术与关键依赖 | 说明 |
| --- | --- | --- |
| **桌面壳层** | `Tauri 2` (`custom-protocol`) · `tauri-plugin-dialog` · `tauri-plugin-opener` | Windows 下基于 `x86_64-pc-windows-msvc` 静态链接 WebView2Loader |
| **后端语言与异步运行时** | `Rust (Edition 2021)` · `tokio` (`rt-multi-thread`) · `futures` | 并发下载、子进程管道实时读取与跨线程任务调度 |
| **网络、序列化与校验** | `reqwest` (`rustls-tls`, `socks`, `stream`) · `serde` / `serde_json` · `toml` · `sha1` / `sha2` / `md-5` · `zip` / `flate2` | 纯 Rust TLS 栈、HTTP/SOCKS5 代理、多算法哈希与归档中央目录校验 |
| **前端界面与 3D 渲染** | `React 18` · `TypeScript 5.6` · `Vite 5` · `skinview3d` | Pomelo Garden 设计语言、3D 皮肤实时预览、Portal 浮层组件 |
| **工程化与自动化** | `pnpm` · `GitHub Actions` (CI + `release.yml`) | 自动类型检查、Rust 单元测试、MSVC 发布构建与 `SHA256SUMS.txt` 生成 |

---

## 下载与使用

1. 前往 [GitHub Releases](https://github.com/youziawa/PomeloLauncher/releases) 下载最新版本的 `pomelo-launcher-windows-x64.exe`（Windows 需系统已安装 Microsoft Edge WebView2 运行时，Windows 10/11 通常已内置）。
2. 将其放入任意独立文件夹后**双击即可运行**，程序会自动在同级目录管理 `.minecraft` 数据。

---

## 从源码构建

### 环境要求
- [Node.js](https://nodejs.org/) (推荐 20+) & [pnpm](https://pnpm.io/) (9+)
- [Rust 工具链](https://rustup.rs/)（构建 Windows 单文件桌面端需安装 `stable-x86_64-pc-windows-msvc` target 及 Visual Studio C++ 生成工具）

### 1. 构建前端资源
```powershell
pnpm --dir ui install
pnpm --dir ui typecheck
pnpm --dir ui build
```

### 2. 运行核心测试与构建 CLI
```powershell
cargo test --manifest-path src-tauri/Cargo.toml --workspace
cargo build --release --manifest-path src-tauri/Cargo.toml -p pomelo-cli
```

### 3. 构建桌面端单文件（Windows MSVC）
```powershell
cargo +stable-x86_64-pc-windows-msvc build --release --manifest-path src-tauri/app/Cargo.toml
```
构建产物位于 `src-tauri/app/target/release/pomelo-launcher.exe`。

---

## 仓库结构

```text
PomeloLauncher/
├── .github/
│   ├── ISSUE_TEMPLATE/           # Issue 反馈模板
│   └── workflows/
│       ├── ci.yml                # 持续集成检查
│       └── release.yml           # Tag 触发自动构建与 GitHub Release 发布
├── docs/                         # 多语言文档
├── rules/
│   └── crash/default.toml        # 外置游戏崩溃诊断规则集
├── src-tauri/
│   ├── Cargo.toml                # 核心工作区清单
│   ├── crates/
│   │   ├── pomelo-core/          # 无 UI 核心库（版本/加载器/Java/账户/实例/资源/启动/更新）
│   │   ├── pomelo-downloader/    # 并发分片下载引擎、镜像重写与完整性校验
│   │   └── pomelo-cli/           # 同源命令行工具
│   └── app/                      # Tauri 2 桌面应用外壳、capabilities 与图标资源
├── ui/                           # React 18 + TypeScript + Vite 前端工程
├── LICENSE                       # GNU GPL-3.0-only 许可证
└── README.md
```

---

## 参与贡献

欢迎通过 [Issues](https://github.com/youziawa/PomeloLauncher/issues) 反馈问题或提出建议。提交 Bug 时，请尽量附上复现步骤以及运行目录下的 `logs/launcher.log` 与 `logs/latest.log`。

提交 Pull Request 前，请确保通过以下检查：
1. `pnpm --dir ui typecheck` 与 `pnpm --dir ui build` 无错误；
2. `cargo test --manifest-path src-tauri/Cargo.toml --workspace` 全部通过；
3. 严格遵守 **GPL-3.0-only** 开源许可与 **Clean-room** 独立实现规范，禁止引入不兼容许可的第三方代码。

---

## 开源许可

本项目基于 [GNU General Public License v3.0 (GPL-3.0-only)](LICENSE) 开源。
