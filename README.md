# PomeloLauncher（柚子启动器）

> 功能全面、体积轻盈、清新易用的跨平台 Minecraft 桌面启动器 · **GPLv3**

## 仓库目录结构

```text
PomeloLauncher/
├── docs/                       # 项目文档
│   ├── AI-PROGRESS.md          # AI 协作进度交接权威（开工必读）
│   ├── DESIGN.md               # Pomelo Garden 设计系统令牌规范
│   ├── 项目企划书.md            # 产品调研、功能分层与架构权威
│   └── archive/                # 早期 M0 验证报告与历史截图归档
├── scripts/                    # GitHub 定时同步脚本（Windows 计划任务）
├── src-tauri/                  # Rust 后端与桌面外壳
│   ├── crates/pomelo-core      # 无 UI 核心库（版本/加载器/Java/账户/实例/资源/整合包/启动）
│   ├── crates/pomelo-downloader# 官方↔BMCLAPI 镜像重写、并发续传、SHA1 校验、natives 解压
│   ├── crates/pomelo-cli       # 命令行工具（java / versions / install / launch / info）
│   └── app/                    # Tauri 2 桌面应用外壳（MSVC 单文件发布）
├── ui/                         # 桌面端 WebView2 前端源码（React 18 + TypeScript + Vite）
├── AGENTS.md                   # 仓库级 AI 协作与工程强制约定
└── LICENSE                     # GPL-3.0 (GPLv3) 许可证
```

## 构建与运行

### 1. 构建前端资源

```powershell
pnpm --dir ui install
pnpm --dir ui typecheck
pnpm --dir ui build
```

### 2. Rust 核心测试与 CLI

```powershell
cd src-tauri
cargo test --workspace
cargo build --release -p pomelo-cli
```

### 3. 构建桌面端单文件可执行程序（Windows MSVC）

```powershell
cargo +stable-x86_64-pc-windows-msvc build --release --manifest-path src-tauri/app/Cargo.toml
```

构建产物位于 `src-tauri/app/target/release/pomelo-launcher.exe`（已静态链接 `WebView2Loader` 并内嵌 `ui/dist` 前端资源，双击即运行，默认使用程序同级 `.minecraft` 目录）。

## 核心特性

- **多目录与三档版本隔离**：支持原地管理多个 `.minecraft` 目录，版本/库/资源共用一份，实例可选「不隔离 / 仅隔离存档 / 完全隔离」。
- **全加载器与整合包**：支持原版、Fabric、Quilt、Forge、NeoForge 安装，以及 Modrinth `.mrpack`、CurseForge、MultiMC 整合包导入。
- **多账户与 3D 皮肤**：支持 Microsoft 正版（系统凭据管理器保存令牌）、`authlib-injector` 外置皮肤站（支持拖拽添加）与离线账户。
- **双源资源中心**：内置 Modrinth 与 CurseForge 搜索、按实例过滤选版本下载与前置依赖解析。
- **全自动 Java 与崩溃诊断**：按游戏版本自动匹配/下载 Java 运行时；异常退出自动诊断并支持一键导出脱敏求助包。

## 文档索引

- [AI 协作进度交接](docs/AI-PROGRESS.md)
- [AGENTS.md 协作强制约定](AGENTS.md)
- [项目企划书](docs/项目企划书.md)
- [Pomelo Garden 设计规范](docs/DESIGN.md)

## 许可

本项目基于 [GNU GPLv3 (GPL-3.0-only)](LICENSE) 开源（Clean-room 独立实现）。第三方服务与公开协议说明见企划书 §9。
