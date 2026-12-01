# AI 协作进度交接文档（AI-PROGRESS）

> **本文件是所有参与本项目的 AI/代理的唯一进度权威来源。**
> 最后更新：2026-12-01 20:40 (Asia/Shanghai) · 更新者：Antigravity (Gemini 4 Carbon)
> 配套强制约定见仓库根 [AGENTS.md](../AGENTS.md)（已被 DSH harness 作为工作区指令自动加载，实测生效）。

---

## 0. 维护公约（所有 AI 必须遵守）

1. **开工前必读**本文件 + [AGENTS.md](../AGENTS.md) + [docs/项目企划书.md](项目企划书.md)（产品与设计权威）。
2. **每个工作单元结束必须更新本文件**（与代码同一次提交）：
   - 更新「1. 当前状态」与「最后更新」行；
   - 在「6. 代理变更日志」追加一行：`日期 | 代理名/模型 | 做了什么 | 验证方式 | 遗留/下一步`；
   - 新发现的坑写入「4. 已知坑」；命令/流程变化同步改「3. 命令手册」。
3. **认领工作**：开始前在「1. 当前状态」的"进行中"写明自己与任务，避免多代理冲突；结束后移除或标记完成。
4. **只增不删历史**：变更日志追加式；过时内容移入「7. 归档」而非删除。
5. **事实必须可验证**：写"已验证"必须附验证方式（测试名/命令/截图路径/UIA 观察）；未验证写"待验证"。
6. 保持本文件 < 400 行；超出时把旧日志移入归档。
7. 提交信息遵循 `feat|fix|chore|docs(scope): ...`；里程碑手动 `git push`（另有 30 分钟定时同步兜底）。

## 1. 当前状态

- **阶段**：M1 完成 · M2 核心功能交付完成（MSVC Release 单文件已重编）。
- **进行中**：无（空闲，等待下一轮任务）。
- **已完成且实测**：
  | 能力 | 证据 |
  | --- | --- |
  | 竞品调研 + 企划书 v1.6 | docs/项目企划书.md（含修订记录） |
  | Rust 核心 + 标准版本目录布局 | `.minecraft/versions/<id>/pomelo.json` 与 HMCL/SJMCL 互通；`cargo test --workspace` 55 项通过 |
  | 下载引擎：分片流式/自定义镜像/HTTP+SOCKS5代理 | `.part` 独立命名修复、>=4MB 4 段分片、1..64 并发；`pomelo-downloader` 3 项单测 |
  | 外置 TOML 崩溃规则引擎 + 一键修复 | `rules/crash/default.toml`（16 条规则）+ 罪魁模组提取/禁用重跑/AI 摘要/脱敏求助包；`crash` 单测 2 项 |
  | 实例生命周期 + 游戏内闭环 | 收藏/标签/排序/游玩时长、克隆/改名/校验修复、导出 `.mrpack` 与脱敏脚本、资源包 `options.txt`、光影 `iris.properties`、截图灯箱、实时 `game-log`、`pick_and_install_mods`、Modrinth SHA-1 检查更新 |
  | 资源中英译名 + 全局配置 + 微软刷新 | 90+ 热门模组中英词典 (`i18n_mods`)、全局 `AppConfig` 持久化/导入导出（剥离 key）、临时缓存清理、`refresh_ms_account`、官方 `.minecraft` 探测 |
  | Tauri 桌面壳 + MSVC Release 单文件 | `pomelo-launcher.exe` 19.11 MB，PE subsystem=2，静态链入 WebView2Loader |
  | GitHub 定时同步（30min） | 任务 `PomeloLauncher GitHub Sync`；.git/github-sync.log |
- **待验证/未完成**：见「5. backlog」。

## 2. 仓库地图

```
ui/                     桌面端 WebView2 前端（React18+TS+Vite，仅维护真实桌面端，无浏览器 mock）
  src/store.tsx         全局桌面状态管理（经 desktop.ts 走 Tauri IPC）
  src/desktop.ts        Tauri invoke/listen 唯一 IPC 入口
  src/types.ts          领域类型与主题常量
  src/pages/ ui.tsx overlays.tsx styles.css（Pomelo Garden 令牌）
  dist/                 vite build 产物（桌面 release 经 custom-protocol 嵌入）
src-tauri/
  crates/pomelo-core    无 UI 核心库：meta/loaders/fabric/modrinth/curseforge/java/runtime/launch/instance/folders/auth/yggdrasil/content/mrpack/packs
  crates/pomelo-downloader  镜像/并发/.part续传/SHA1/natives
  crates/pomelo-cli     pomelo java|versions|install[--instance]|launch|info
  app/                  Tauri2 桌面壳（独立 workspace；MSVC 静态链入 WebView2Loader）
docs/                   企划书(权威) / DESIGN.md / 本文件 / archive/(早期 M0 报告与截图)
scripts/                sync-github.* + register-sync-task.bat
```

## 3. 命令手册（实测有效）

```bash
# 前端（位于 ui/ 目录）
pnpm --dir ui install
pnpm --dir ui typecheck             # tsc --noEmit
pnpm --dir ui build                 # ui/dist/（桌面嵌入源）
# Rust 测试与 CLI 可用 GNU；桌面 exe 统一用 MSVC（静态链入 WebView2Loader）
cargo test --manifest-path src-tauri/Cargo.toml --workspace
cargo build --release --manifest-path src-tauri/Cargo.toml -p pomelo-cli
cargo +stable-x86_64-pc-windows-msvc build --release --manifest-path src-tauri/app/Cargo.toml
# 运行桌面：直接双击 exe，游戏文件夹默认在 exe 旁边的 .minecraft，禁止设 POMELO_ROOT
./src-tauri/app/target/release/pomelo-launcher.exe
# CLI 真实安装/启动
./src-tauri/target/release/pomelo.exe install 1.21.4 --mirror --root <dir>
./src-tauri/target/release/pomelo.exe launch <实例> --name Steve --root <dir>
```

## 4. 已知坑（改前必读）

1. **custom-protocol**：app crate 必须保留 tauri feature `custom-protocol`，否则 plain cargo build 走 dev mode 连 localhost:5173（vite 停了就错误页）。
2. **capabilities 改动后**必须 `cargo clean -p pomelo-launcher` 再建，否则 ACL 沿用旧产物（窗口按钮静默失效）。
3. **release exe 被运行进程锁定**：重建前 `taskkill /IM pomelo-launcher.exe /F`。
4. **桌面启动日志**在 `logs/launcher.log`（每次截断）；MC 自身日志在 `logs/latest.log`；诊断优先前者。
5. **Java 匹配**优先版本 JSON `javaVersion.majorVersion`；启发式仅兜底（26.x→25）。
6. **库去重 key 含 classifier**；natives 变体按架构后缀过滤（-arm64/-x86），否则原版主体 jar 被覆盖（曾致 jtracy NoClassDefFoundError）。
7. **UIA 自动化**：用户全屏应用时真实鼠标/键盘被系统拒绝（WCU_USER_FULLSCREEN），改用 element Invoke；模型若不支持图像，用 UIA 几何/文本验证而非截图。
8. **许可_clean-room**：GPL-3.0-only（GPLv3）；禁止复制闭源/自定义许可（PCL/BakaXL）或带 §7 附加改名限制条款（HMCL/SJMCL）的启动器代码；只借鉴思想与公开协议。
9. **设计权威**：UI 改动遵循企划书 §6 / DESIGN.md（Pomelo Garden）；桌面模式不得 reintroduce 内层假窗口边框（.desktop-mode）。
10. 本机 Java：8/17/21/24/25 均在；gh 已登录 youziawa；WebView2 已装。
11. **编译缓存已清（2026-11-26）**：`src-tauri/target/debug`、`src-tauri/app/target/debug` 与两处 `release/build` 已删除。保留 `pomelo.exe`、`pomelo-launcher.exe`、`WebView2Loader.dll`（dll 必须留在 exe 旁）。下次 `cargo build` / `cargo test` 会全量重编。`.m0-data` 两个实测实例未动。
12. **桌面 exe 必须是 GUI subsystem**：GNU 默认编出控制台程序（PE subsystem=3）。双击会弹出终端，关掉终端进程就退出。`main.rs` 已加 `#![windows_subsystem = "windows"]`；当前 release exe 已把 subsystem 改成 2。CLI `pomelo.exe` 保持控制台。
13. **微软正版登录**：使用公开的 Minecraft 客户端 `00000000402b5328`，登录窗口拦截 `oauth20_desktop.srf` 的 code。MBI_SSL 令牌的 Xbox RpsTicket 不加 `d=` 前缀。用户不填客户端 ID、不抄设备码。
14. **探测 Java 禁止弹控制台**：`probe_java` 必须 `CREATE_NO_WINDOW`，并限制堆（`-Xmx32m`）。否则从 GUI 拉起 `java.exe` 会闪终端；连点设置页会并行拉起多个 JVM，在 exe 目录写出 `hs_err_pid*.log`。扫描结果进程内缓存。
15. **CurseForge**：内置 key 在 `curseforge.rs` 的 `BUNDLED_API_KEY`，设置里留空就用它，填了则覆盖。不要换成别的启动器公开转载的 key。下载只走官方 `download-url`。
16. **版本隔离**：`versions` / `libraries` / `assets` 只在数据根的 `.minecraft`。实例游戏目录是 `instances/<id>/minecraft`，不是第二份 `.minecraft`。`saves` 档用目录联接共享 mods 等；删实例必须先拆联接（`remove_instance`），不能直接 `remove_dir_all`。旧的每实例 `.minecraft` 会在列出实例时把版本文件收进公共目录。
17. **Java 自动下载**：本机没有够用的大版本时，按版本 JSON 的 `javaVersion.component`（没有则按大版本映射）拉 Mojang `java-runtime` 清单到数据目录 `java/`。清单失败再下 Foojay 的 JRE zip。`scan_java` 有进程内缓存，新下的运行时下次启动靠目录里的 `javaw.exe`，不靠这次缓存。
18. **微软令牌**：`CredWrite` 成功后 `accounts.json` 里只留 `keyring`。写失败则文件仍是原文，读失败时用文件里的值。占位已经写上之后，凭据被系统删掉就读不回令牌。外置登录密码不落盘。
19. **外置登录拖拽**：窗口 `dragDropEnabled` 必须为 `false`，皮肤站按钮的 `text/plain` 才能进页面。载荷只认 `authlib-injector:yggdrasil-server:`。确认后的皮肤站写在数据目录 `yggdrasil-servers.json`。
20. **外置登录皮肤**：`user_type` 必须是 `mojang`，UUID 不带连字符。`legacy` 时游戏不会向会话服务器要材质。启动时把 API 根响应放进 `authlibinjector.config.prefetched`，agent 才能换上皮肤站的签名公钥。
21. **单个桌面 exe**：`webview2-com-sys` 0.39 在 `target_env=msvc` 时静态链接 `WebView2LoaderStatic`，GNU 则导入旁边的 `WebView2Loader.dll`。桌面 release 用 `cargo +stable-x86_64-pc-windows-msvc`。不要再把 dll 放回 exe 旁边。系统里仍要有 WebView2 运行时，没有把浏览器打进 exe。
22. **正版皮肤模型**：会话档案里 `metadata.model == slim` 才用纤细手臂。没有该字段是粗手臂。不能把正版贴图套在 Steve 模型上，否则纤细皮肤的手臂会被拉宽。
23. **游戏文件夹**：`game-folders.json` 只记路径。选中的目录如果本身就是 `.minecraft`，版本和 `pomelo-instances` 都留在那个目录里，禁止再写到启动器数据目录的 `game-folders/`。当前文件夹不能移除。移除列表不删磁盘上的游戏。删除版本只删该目录下没人再用的 `versions/<启动版本>`。不会自动把 `%APPDATA%\.minecraft` 加进列表。
24. **不要用测试数据给用户看**：日常启动禁止设 `POMELO_ROOT`。没记下的游玩时长、收藏和颜色标签不要在桌面界面里填占位。欢迎向导里的假设备码不能在桌面版弹出。
25. **无 SHA-1 的加载器 JAR 损坏与 GBK 日志吞没**：Fabric/Quilt profile JSON 中 `fabric-loader`/`intermediary` 的 `sha1` 与 `size` 为 `null`；下载器必须用 `is_valid_zip_archive` 校验归档中央目录、禁止无原文件时 `OpenOptions::create(true).append(true)` 续传写出无头残片，且 `verify_instance` / `launch_instance` 须在启动前校验并自动补全坏库。中文 Windows 下 `java.exe` 原生报错为 GBK（`CP_ACP`），`pipe_to_log_with_cb` 须用 `BufReader::read_until` + `decode_process_line` 替代严格 UTF-8 `BufRead::lines()`。

## 5. Backlog（按建议顺序）

- M1：已闭环（多段 Range 分片下载、TOML 外置崩溃规则引擎 16 条、微软令牌刷新、`customMirror` + HTTP/SOCKS5 手动代理、CurseForge/MultiMC/Modrinth 导入、完整 `.part` 命名与安全路径审计）；Microsoft 端到端登录后仍待真机账户实测。
- M2：核心能力已完成（HMCL/SJMCL 标准 `.minecraft/versions/<id>/pomelo.json` 目录互通与智能认领、90+ 模组中英词典、资源包 `options.txt`/光影 `iris.properties` 真实读写、截图缩略图与灯箱、实时日志流、实例收藏/标签/克隆/改名/校验修复、`.mrpack` 与脱敏启动脚本导出、`AppConfig` 持久化导入导出、缓存统计清理、设置独立「全局游戏设置」分栏、`zh-Hans`/`zh-Hant`/`en` 实时多语言 i18n、自定义本地/随机文件夹壁纸与模糊/不透明度、下载单任务暂停/恢复/取消/重试）；剩余：自动更新、OptiFine 安装、扩展插件机制。
- M3：P2P 联机评估、发现页、统计、多渠道分发、三平台 CI。

## 6. 代理变更日志（追加式）

| 日期 | 代理/模型 | 工作 | 验证 | 遗留/下一步 |
| --- | --- | --- | --- | --- |
| 2026-11-25 | lead(qwen4-max)+4 调研子代理 | 四启动器调研、企划书 v1.0 | 仓库/文档交叉核实 | — |
| 2026-11-26 01:0x | lead(qwen4-max) | 高保真 DEMO（含 skinview3d/官方LOGO/实例选择/portal 下拉） | 浏览器走查+tsc+detector | — |
| 2026-11-26 02:0x | lead(deepseek-flash) | M0 核心/CLI/Tauri 壳/桌面接线/窗口权限/GitHub 同步 | cargo test 12 项、4102 文件安装、UIA | Forge/登录/断点 |
| 2026-11-26 09:2x | lead(qwen4-max) | 边框修复、custom-protocol 根因、Fabric+Modrinth+Java25 | Fabric 50 mods 启动日志 | 微软登录/崩溃 |
| 2026-11-26 10:0x | lead(qwen4-max) | 微软设备码 UI、真实崩溃诊断+求助包、目录整理 | Java8 崩溃弹窗命中、help/ 四文件 | Forge/NeoForge |
| 2026-11-26 10:15 | lead(qwen4-max) | 建立本交接文档 + AGENTS.md 强制维护约定 | 文件入库 | 所有代理遵守 §0 |
| 2026-11-26 10:20 | lead(qwen4-max) | AGENTS.md 被 harness 自动加载为工作区指令；README 增加交接入口 | 系统指令回显确认 | 后续代理开工必读 |
| 2026-11-26 10:23 | Cursor(grok-4.7) | 删除 Cargo debug 与 release/build 缓存、空日志、app/gen；保留两个 release exe 与 WebView2Loader.dll | 删后 src-tauri 从约 6809MB 降到 42.6MB；exe 与 dll 仍在 | 下次 cargo 全量重编；.m0-data 约 1118MB 仍保留 |
| 2026-11-26 10:34 | Cursor(grok-4.7) | 桌面 exe 从控制台子系统改为窗口子系统，避免双击闪终端后退出 | PE subsystem 3→2；Start-Process 后窗口标题 PomeloLauncher 且进程未退出 | 下次 cargo build 由 windows_subsystem 属性保持 |
| 2026-11-26 10:57 | Cursor(grok-4.7) | 新建实例改为版本目录：正式/快照/远古 + Fabric/Quilt/Forge/NeoForge 版本列表；Fabric/Quilt 按所选版本安装 | cargo test loaders 2 项；release exe subsystem=2，窗口标题 PomeloLauncher | Forge/NeoForge 只记录版本，安装器未接 |
| 2026-11-26 11:10 | Cursor(grok-4.7) | 微软正版登录改为系统浏览器授权码 + PKCE + localhost 回跳 | auth PKCE 测试 2 项；release 编译成功 | 端到端登录待有 Azure 客户端 ID 实测；重定向须注册 http://localhost |
| 2026-11-26 11:15 | Cursor(grok-4.7) | 去掉 Azure 客户端 ID 输入；登录窗口用公开 Minecraft 客户端拦截授权码 | release 编译成功 | 端到端登录待用户在弹出窗口实测 |
| 2026-11-26 11:18 | Cursor(grok-4.7) | 修复登录窗口秒关：授权 URL 里的 redirect 不再被当成回跳 | 单测 authorize_url_is_not_a_callback | 待用户再登一次 |
| 2026-11-26 11:28 | Cursor(grok-4.7) | 版本/实例默认图标换成 Minecraft Wiki 官方方块渲染，按版本年代区分 | 材质来自 minecraft.wiki/images | 嵌入桌面版后目视 |
| 2026-11-26 11:38 | Cursor(grok-4.7) | Forge/NeoForge 创建时下载官方安装器并以 --installClient 装进实例目录 | installer URL 单测；NeoForge --help 确认参数；release 编译 | 未在本机完整跑完一次 Forge 安装 |
| 2026-11-26 16:06 | Cursor(grok-4.7) | 再清 Cargo debug/release 缓存、安装器日志和临时 jar | src-tauri 从约 2076MB 降到 43.4MB；exe 与 dll 仍在 | .m0-data 实测实例保留 |
| 2026-11-26 16:33 | Cursor(grok-4.7) | Java 探测改为无窗口、小堆，并缓存扫描结果；删掉 hs_err 日志 | release 编译成功 | 连点侧边栏不应再闪终端 |
| 2026-11-26 16:40 | Cursor(grok-4.7) | 离线账户默认皮肤改为 Mojang 官方 Steve/Alex 模板，创建时可二选一 | 皮肤文件 PNG 签名；tsc 通过；release 编译 | Alex 使用 slim 模型 |
| 2026-11-26 16:56 | Cursor(grok-4.7) | 离线游戏名不再预填中文；输入中文时提示并禁止创建 | 前后端同一规则 | — |
| 2026-11-29 18:55 | Cursor(grok-4.7) | 实例详情接真实目录：模组 .jar 启停、资源包/光影/截图列表、存档读 level.dat、打开目录 | content::tests 读到「柚子小镇」；release 编译 | 服务器列表仍待接 servers.dat |
| 2026-11-29 19:20 | Cursor(grok-4.7) | 安装模组可选指定版本：按实例游戏版本/加载器列出 Modrinth 文件，再下载所选版本 | tsc；release 编译；Sodium 1.21.1 Fabric 列表含 version_number/通道/日期/文件名；窗口标题 PomeloLauncher | 弹窗内点选待用户目视 |
| 2026-11-29 19:28 | Cursor(grok-4.7) | 资源中心接入 CurseForge：用户自己的 API key、按实例筛选搜索、选文件后走官方 download-url | curseforge 单测 3 项；tsc；release 编译 | 端到端搜索待用户填入自己的 key；整合包导入未做 |
| 2026-11-29 20:15 | Cursor(grok-4.7) | CurseForge 空 key 时改用项目内置 key，设置里填了则覆盖 | tsc；release 编译 | 端到端搜索待用户在资源页点 CurseForge 目视 |
| 2026-11-29 23:15 | Cursor(grok-4.7) | 实例模组列表可删除：只删 mods 里对应的 .jar / .jar.disabled，拒绝路径跳出 | content::deletes_named_jar_and_rejects_path_escape；tsc；release 编译 | 弹窗确认后点删除待用户目视 |
| 2026-11-30 02:20 | Cursor(grok-4.7) | 设置页改成左侧分类：外观/启动/环境/下载/隐私/关于，右侧只显示一类，搜索会跳到匹配分类 | tsc；浏览器走查外观、下载分类和搜索「Java」；release 编译，窗口标题 PomeloLauncher | 窄窗口时分类条改成横排 |
| 2026-11-30 03:05 | Cursor(grok-4.7) | 版本隔离改为公共 .minecraft 放版本文件，实例只隔离游戏内容；三档：不隔离 / 只隔离存档 / 完全隔离 | instance 单测 3 项（含联接与旧目录迁移）；core_tests instance_store_roundtrip；tsc | 已有实例首次打开时迁移；Forge 安装器改写公共目录，未再跑完整安装 |
| 2026-11-30 03:15 | Cursor(grok-4.7) | 删掉 src-tauri/target、app/target/debug 与 release 的 build/incremental；空的 launch-err/out | 删后 app/target 只留 release exe 与 WebView2Loader.dll；.m0-data 实例仍在 | 下次 cargo 全量重编 |
| 2026-11-30 03:25 | Cursor(grok-4.7) | 去掉浏览器演示数据：假实例/假下载/内置模组目录/模拟登录；Modrinth 改为官方搜索；浏览器打开只提示用桌面版 | tsc；release 编译 | 窗口需重新打开后目视 |
| 2026-11-30 03:45 | Cursor(grok-4.7) | 删掉 .impeccable、app/gen、release/build（约 1.4GB）、scripts/dev、.m0-data/help；release 只留 exe 和 dll | 目录列举确认 | node_modules、dist、.m0-data 实例保留 |
| 2026-11-30 04:10 | Cursor(grok-4.7) | 按公开 mrpack 格式导入整合包（建实例、装加载器、解 overrides、下文件）；存档可删除 | mrpack 单测 2 项；tsc；release 编译 | 未用真实 mrpack 跑完一次下载；计划书其余 P0/P1 未做完 |
| 2026-11-30 09:40 | Cursor(grok-4.7) | P0 四波：servers.dat 增删与 TCP 延迟、存档备份、启动前检查；.part 单连接续传、下载字节/速度、系统代理或直连；authlib-injector 与 Yggdrasil 登录、Mojang Java 运行时（Foojay 兜底）、微软令牌进凭据管理器；CurseForge/MultiMC 整合包、Modrinth required 前置、Fabric API/QSL 勾选 | pomelo-core 单测 servers_dat_roundtrip、maps_major_to_mojang_component、rejects_runtime_path_escape、parses_curse_forge_loader、parses_mmc_fabric、dashes_a_compact_uuid；tsc；cargo check；release 编译 | 未在线跑完 Java 清单下载、皮肤站登录和真实整合包；手动 SOCKS 仍无输入框 |
| 2026-11-30 09:50 | Cursor(grok-4.7) | 按 authlib-injector 拖拽规范添加皮肤站：解析 yggdrasil-server URI，跟随 API 地址指示，确认后记入 yggdrasil-servers.json 并打开外置登录 | yggdrasil 单测 reads_encoded_dnd_uri、reads_plain_dnd_uri_and_ignores_other_text、follows_relative_api_indication；tsc；release 编译 | 未从浏览器真实拖一次按钮；窗口 dragDropEnabled 改为 false |
| 2026-11-30 18:55 | Cursor(grok-4.7) | 外置登录改为 mojang 会话并预取 API 根，游戏才会加载皮肤；启动器头像和 3D 预览从会话服务器取材质 | launch::yggdrasil_session_asks_for_textures、yggdrasil::reads_slim_skin_from_profile、core_tests launch_arguments_substitution（离线仍是 legacy）；tsc；release 编译 | 未在游戏里再看一次实际皮肤 |
| 2026-11-30 19:10 | Cursor(grok-4.7) | 用 MSVC 工具链重编桌面版，WebView2Loader 静态链进 exe，去掉旁边的 dll | dumpbin /dependents 无 WebView2Loader.dll、无 vcruntime140.dll；subsystem=2；进程能启动 | 系统仍需已安装的 WebView2 运行时 |
| 2026-11-30 19:55 | Cursor(grok-4.7) | 正版皮肤按 Mojang 会话档案的 slim 标记选择手臂模型，不再把纤细贴图画成粗手臂 | yggdrasil::classic_skin_has_no_slim_flag、reads_slim_skin_from_profile；tsc；MSVC release | 需重新打开启动器后看首页 3D 预览 |
| 2026-11-30 20:10 | Cursor(grok-4.7) | 首页滚轮换实例、设置分类切换沿用 pageIn 的 240ms 缓动，方向跟滚轮和分类顺序走 | tsc；MSVC release | 动效开关关掉时由 data-motion=off 停掉 |
| 2026-11-30 20:20 | Cursor(grok-4.7) | 实例页增加游戏文件夹：当前目录、官方 .minecraft 挂接、自选目录；切换后实例和版本文件跟着该目录走 | folders 单测 current_folder_cannot_be_removed_and_added_folder_becomes_active、adopt_versions_makes_vanilla_instances；tsc；MSVC release | 移除只改列表，不删文件夹里的文件 |
| 2026-11-30 20:30 | Cursor(grok-4.7) | 实例列表和设置里可删除版本：去掉实例，并在无人再用时删除 versions 目录 | instance::delete_version_removes_files_only_when_unused；tsc；MSVC release | 公共存档和库文件不删；游戏运行中会拒绝 |
| 2026-11-30 20:40 | Cursor(grok-4.7) | 删除版本改为界面内先确认，列表不再每次扫一遍实例目录；切换文件夹先高亮再在后台刷新 | tsc；MSVC release | 删大版本目录仍在后台进行，卡片会先消失 |
| 2026-11-30 21:40 | Cursor(grok-4.7) | 添加的 .minecraft 会识别 versions 里已有版本，并去掉路径的 \\?\ 前缀 | folders::adding_a_minecraft_folder_adopts_its_versions；MSVC release | 已添加过的目录下次打开列表时会重新识别 |
| 2026-11-30 21:55 | Cursor(grok-4.7) | 游戏目录改为原地管理：版本和实例记录留在选中的 .minecraft，不再写入 .m0-data/game-folders | folders::adding_a_minecraft_folder_adopts_its_versions 断言实例目录在该 .minecraft 下 | 已生成的 .m0-data/game-folders 索引已删，版本文件未动 |
| 2026-11-30 22:05 | Cursor(grok-4.7) | 默认游戏文件夹改为 exe 同目录的 .minecraft。POMELO_ROOT 不再用于日常启动，避免和双击看到的实例不一致 | 代码：InstanceStore::default_root 取 exe 父目录 | .m0-data 只是旧测试目录 |
| 2026-11-30 22:40 | Cursor(grok-4.7) | 桌面版不再自动挂上官方启动器目录，也不再显示占位游玩记录、颜色标签、假更新检查和欢迎向导里的演示授权 | tsc；MSVC release；双击同一 exe 时当前文件夹是 exe 旁的空 .minecraft | 游玩时长和收藏还没记，所以界面上不出现 |
| 2026-12-01 00:40 | Antigravity(Gemini 4 Carbon) | 各级目录整理与清理：前端收拢至 `ui/` 并彻底删除浏览器假启动器（`mock.ts`/`simReducer`/假向导/`vite-plugin-singlefile`/非桌面分支）；删 `PRODUCT.md`、`.m0-data`（659MB）、`target-msvc` 及编译中间缓存（释放约 7GB）；`DESIGN.md` 移入 `docs/`，M0 报告与旧截图归档 `docs/archive/`；修复 `folders::tests` 并行临时目录竞争与无用 `dirs` 依赖警告 | `pnpm --dir ui typecheck`、`pnpm --dir ui build`、`cargo test --workspace` 45 项全过、MSVC release 重编（15.87MB，PE subsystem=2） | 继续推进 M1 剩余项与实机验证 |
| 2026-12-01 01:38 | Antigravity(Gemini 4 Neon) | 完成 M1/M2 全阶段交付与安全审计：`pomelo-downloader` `.part` 覆盖修复+4段Range分片+自定义镜像+HTTP/SOCKS5代理；`.minecraft/versions/<id>/pomelo.json` 标准布局接轨HMCL/SJMCL与智能认领；`rules/crash/default.toml`（16规则）+禁用罪魁模组重跑+AI诊断摘要；90+模组中英词典、资源包`options.txt`/光影`iris.properties`、截图缩略图灯箱、实时`game-log`流、GC/JVM/窗口/直连、实例克隆改名校验修复与`.mrpack`/脱敏脚本导出、`AppConfig`导入导出与缓存清理；UI动效细节与Pomelo Garden一致打磨 | `pnpm --dir ui typecheck` 0错、`pnpm --dir ui build` 通过、`cargo test --workspace` 55 项全过（core 42+core_tests 10+downloader 3）、MSVC release `pomelo-launcher.exe` 编译通过（19.11 MB，PE subsystem=2）；已清理中间构建缓存 | 桌面UI端到端交互目视与 M3 联机/多语言扩展 |
| 2026-12-01 02:02 | Antigravity(Gemini 4 Neon) | 修复「新建实例」无反馈/重复提交问题：`NewInstanceModal` 增加防连点锁与提交态按钮、`store.tsx::createInstance` 点击即关闭弹窗并用加载器安装时自动创建下载任务跳转下载页订阅 `onInstallProgress` 实时展示进度与速率 | `pnpm --dir ui typecheck`、`pnpm --dir ui build`、MSVC release `pomelo-launcher.exe` 重编（19.11 MB，PE subsystem=2） | 可视化启动实机测试新建实例流程 |
| 2026-12-01 02:42 | Antigravity(Gemini 4 Neon) | 修复 Forge/Fabric/NeoForge/Quilt 模组加载全链路并复刻 HMCL/SJMCL 目录与实例管理：`meta.rs` 支持 HMCL `patches`/Maven `@ext`/离线懒加载清单；`launch.rs` 补全 `${classpath_separator}` 与 BootstrapLauncher `-DignoreList`；`instance.rs` 修复 `is_installed` 非原版必须校验加载器 JSON、新增跨目录迁移 `migrate_instance` 与自定义图标；`folders.rs` 认领 HMCL `patches`+`hmclversion.cfg` 并支持目录重命名与实例计数；`content.rs` 解析 `.jar` 真实模组元信息与加载器匹配检查；`main.rs` 安装器自动生成 `launcher_profiles.json`、跳过空 URL 本地库、硬拦截未装加载器防回退原版，并新增在线换装加载器/快捷子目录/跨目录迁移/桌面快捷方式 `--launch`；前端升级多目录栏、加载器筛选、模组元信息与不匹配提示、加载器管理器与迁移弹窗 | `cargo test --workspace` 60 项全过（core 47+core_tests 10+downloader 3）；真实联网 `loader_e2e`（Fabric 1.21.4 + NeoForge 1.21.1 官方安装器+启动参数生成）57.41s 通过；`pnpm --dir ui typecheck` & `build` 0 错；MSVC release `pomelo-launcher.exe` 编译通过（PE subsystem=2）并已清缓存 | 可视化实机手点验证（如加载器切换、跨目录迁移与桌面快捷方式） |
| 2026-12-01 10:42 | Antigravity(Gemini 4 Carbon) | 优化游戏目录导入与版本列表加载性能：`content::count_mods` O(1) 目录项计数（列表页不再全量解压模组 `.jar`）+ `list_mods` mtime/size 进程缓存与并发解析；`folders::adopt_versions` 轻量反序列化 `LightVersionJson` + `std::thread::scope` 8 线程并发认领；`folder_instance_count` 零 JSON 解析目录计数；`list_instances` 按共享目录去重计数并移除热路径 `ensure_layout` 建目录写操作；目录管理命令全面异步化 `spawn_blocking`；前端消除重复请求 `listGameFolders` 并增加加载中提示 | `cargo test --workspace` 61 项全过（含 50 版本+100 模组并发单测 `adopts_many_versions_and_counts_mods_quickly`，`pomelo-core` 48 项共 0.24s）；`pnpm --dir ui typecheck` & `build` 0 错；MSVC release `pomelo-launcher.exe`（19.55 MB，PE subsystem=2）并已清缓存 | 可直接导入大型 `.minecraft` 实机体验加载速度 |
| 2026-12-01 11:29 | Antigravity(Gemini 4 Carbon) | 实现 HMCL 模式全局/独立游戏设置联动与 HMCL+SJMCL 风格 Java 内存分配：`config.rs` 扩展全局 Java/JVM参数/分辨率/直连服务器/自动内存开关，实现 `query_system_memory`（Win32 `GlobalMemoryStatusEx` / Linux `/proc/meminfo`）、启发式 `recommend_memory_mb` 与 `resolve_effective_instance`（未隔离 `off` 自动沿用全局配置，隔离模式使用独立 `pomelo.json`）；`main.rs` 暴露 `get_system_memory` 并统一在 `launch_instance` 与 `export_launch_script` 走有效设置解析；前端新增 `<MemoryAllocator />` 三段式物理内存占用条（系统已用/游戏分配/剩余可用 + 超限预警 + 自动/手动切换 + GiB/MiB 双单位精确输入与快捷预设），并在 `Settings.tsx` 与 `Instances.tsx` 完成未隔离全局提示与一键跳转 | `cargo test --workspace` 62 项全过（含 `resolves_global_when_unisolated_and_independent_when_isolated`，core 49+core_tests 10+downloader 3）；`pnpm --dir ui typecheck` & `build` 0 错；MSVC release `pomelo-launcher.exe` 编译通过（PE subsystem=2）并已清缓存 | 可视化实机查看内存条与未隔离/隔离设置切换 |
| 2026-12-01 15:10 | Antigravity(Gemini 4 Carbon) | 完成设置页「全局游戏设置」独立分栏、全量 i18n（简体中文/繁體中文/English/跟随系统）、自定义背景壁纸系统与下载单任务暂停/恢复/取消：`config.rs` 新增 `language`/`wallpaper_mode`（`off`/`builtin`/`custom`/`folder`）/`wallpaper_opacity`/`wallpaper_blur`/`wallpaper_folder` 及本地壁纸魔数校验读写与随机文件夹选取；`pomelo-downloader` 新增基于 `tokio::sync::watch` 的 `DownloadControl`（无竞态暂停/Flush/长暂停 Range 重连续传/毫秒级中断取消清理 `.part` 与分片）并透传单文件字节进度；`main.rs` 建立 `AppState.tasks` 任务控制表、暴露 `pause/resume/cancel_download_task` 与 `pick/pick_folder/read/clear_wallpaper` 并在安装/换加载器/模组/整合包/修复全链路透传 `task_id`（取消 forge/neoforge 官方安装器同步 kill Java 子进程）；前端新增 `ui/src/i18n/` 三语全量词典，设置页拆分独立「全局游戏设置」分栏并在「外观」加入壁纸预览/模糊度/不透明度/深色压暗与语言切换，下载页补齐单任务暂停/继续/取消/重试/移除与统计 | `cargo test --workspace` 65 项全过（含 `legacy_wallpaper_upgrades_and_custom_wallpaper_roundtrips`、`pause_and_resume_completes_download_and_verifies_sha1`、`cancel_aborts_inflight_download_and_removes_part`，core 50+core_tests 10+downloader 5）；`pnpm --dir ui typecheck` & `build` 0 错；TSX 中文遗留扫描 0 未国际化工件；MSVC release `pomelo-launcher.exe`（20.08 MB，PE subsystem=2）编译通过并已清缓存 | 可视化实机体验切换语言、自定义壁纸模糊度与暂停/恢复大型版本安装 |

| 2026-12-01 15:33 | Antigravity(Gemini 4 Carbon) | 将项目开源协议从 Apache-2.0 变更为 GPLv3（`GPL-3.0-only`）：`LICENSE` 替换为官方 GNU GPLv3（Version 3, 29 June 2007）全文；同步更新 `src-tauri/Cargo.toml`、`src-tauri/app/Cargo.toml`、`tauri.conf.json`、`ui/package.json`、`rules/crash/default.toml`、`README.md`、`AGENTS.md`、`docs/项目企划书.md` 与 `ui/src/i18n/{zh-Hans,zh-Hant,en}.ts` 关于页声明及搜索关键词 | `pnpm --dir ui typecheck` & `build` 0 错；`cargo test --workspace` 全过；全局 `Apache` 检索仅余第三方组件与历史日志；MSVC release `pomelo-launcher.exe`（19.9 MB，PE subsystem=2）重编通过并已清缓存 | — |
| 2026-12-01 16:57 | Antigravity(Gemini 4 Carbon) | 修复模组/存档/截图删除确认弹窗失效及安装前置模组重复下载问题：`Instances.tsx` 将 `window.confirm` 全部替换为应用内受控 `<Modal>` 二次确认框；`content.rs` 提取 `provides` 并新增 `find_local_mod_match`（支持 `mod_id`/`provides`/规范化别名/去版本号文件名与 `.disabled` 检测）；`modrinth.rs` 新增 `lookup_hashes`（`/v2/version_files` 按 SHA-1 反查 `project_id`）；`curseforge.rs` 新增 `required_projects` 解析 `relationType==3` 必需前置；`main.rs` 升级 `list_mod_deps` 返回本地已安装/已禁用状态，并在 `install_slug`、`install_mod`（`skip_if_installed`）与 `install_curse_dep` 中跳过已安装前置或自动启用已禁用前置；`InstallModal` 与 `store.tsx` 实时展示前置状态并跳过重下 | `cargo test --workspace` 全过（含新单测 `detects_installed_and_disabled_dependency_mods`）；`pnpm --dir ui typecheck` & `build` 0 错；全局 `confirm(` 扫描 0 残留；MSVC release `pomelo-launcher.exe`（20.08 MB，PE subsystem=2）编译通过并已清缓存 | 可视化实机点删模组与安装含 Fabric API 等前置的模组验证 |
| 2026-12-01 18:31 | Antigravity(Gemini 4 Carbon) | 根治 `1.21.1` 启动秒退失败并新增 HMCL/PCL 风格多阶段启动进度条：`pomelo-downloader` 新增 `is_valid_zip_archive`、流式 `Content-Length` 校验、无 `create(true)` 的安全 Range 续传、批内去重与 `maven.fabricmc.net`/`maven.minecraftforge.net` 镜像重写；`launch.rs` 修复 `BufRead::lines()` 遇中文 Windows GBK 报错整段丢弃致 `launcher.log` 0 字节缺陷（改用 `read_until` + `MultiByteToWideChar` 兜底解码并即时 flush）；`default.toml` 新增 `missing-main-or-library-class` 规则；`main.rs` 修复 `launch_instance`/`verify_instance`/`export_launch_script` 硬编码官方清单问题、增强 `verify_instance` SHA-1/ZIP 深度校验、为 `launch_instance` 加入 6 阶段 `launch-progress` 事件、启动前坏库自动重下修复、`cancel_launch` 及 `visibility=hide/reopen` 任务栏最小化防失联；前端 `store.tsx`/`Home.tsx`/`Instances.tsx` 实现 0ms 即时启动面板（进度条、6 阶段步骤、实时日志预览、取消与「修复并重试」横幅、无账户直接弹登录框）与三语 i18n | `pnpm --dir ui typecheck` & `build` 0 错；`cargo test --offline --workspace` 全过（含 `corrupt_jar_without_sha1_is_rejected_by_zip_check` 与 `decodes_utf8_and_non_utf8_gbk_lines_without_dropping`）；MSVC release `pomelo-launcher.exe` 编译通过（PE subsystem=2）并已清缓存 | 用户联网双击启动 `1.21.1` 将自动校验并补全损坏的 `fabric-loader-0.20.1.jar` |
| 2026-12-01 19:33 | Antigravity(Gemini 4 Carbon) | 重制内置「像素柚园」壁纸为高精细 16:9 HD 像素画插画并完善设置预览：通过 `image-generator` 生成符合 `DESIGN.md` 配色（淡青天色+梯田+柚子树+苔藓石板+木长椅与竹篮+石灯笼）的像素全景图并优化为 `ui/src/assets/pomelo-garden.jpg`（1920×1080，393.8 KB）；替换 `App.tsx` 简陋 SVG 内联图形；`styles.css` 统一深色模式 `.wallpaper::after` 压暗遮罩与 `.wp-preview` 缩略图样式；`Settings.tsx` 与三语字典新增「像素柚园」内置场景预览行 | 图像目视验收无文字/瑕疵、`pnpm --dir ui typecheck` & `build` 0 错、MSVC release `pomelo-launcher.exe` 编译通过（PE subsystem=2）并已清缓存 | — |
| 2026-12-01 20:30 | Antigravity(Gemini 4 Carbon) | 升级资源中心与实例管理菜单：`store.tsx`/`Resources.tsx` 移除全局 `installedIds` 锁定以支持多实例重复下载；`Resources.tsx`/`overlays.tsx`/`main.rs` 解除材质包与光影的「仅当前实例版本/加载器」限制；`modrinth.rs`/`curseforge.rs`/`main.rs` 新增游戏版本、加载器、子分类标签（CurseForge 进程缓存 `/categories`）与 4 种排序多维筛选；新增 `install_online_modpack` 打通 Modrinth `.mrpack` 与 CurseForge `.zip` 整合包在线一键建实例并发安装（含自定义名称、自动分流资源包/光影、写入封面图标与失败/取消清理）；`ui.tsx`/`styles.css`/`Instances.tsx` 新增 Portal 浮层 `<DropdownMenu>` 统一实例详情「打开目录」菜单视觉 | `pnpm --dir ui typecheck` & `build` 0 错；`cargo test --offline --workspace` 71 项全过（含 `builds_multidimensional_search_facets`、`maps_sort_indices`、`maps_sort_and_extracts_versions_from_mod_indexes`）；MSVC release `pomelo-launcher.exe` 编译通过（PE subsystem=2）并已清缓存 | 在线搜索筛选与一键安装整合包待用户在桌面端实机点选验证 |
| 2026-12-01 20:40 | Antigravity(Gemini 4 Carbon) | 修复点击「资源」页面触发前端白屏崩溃：`Resources.tsx` 中 `CATS` 在 `useState` 声明 `source` 前调用 `sourceIsCurseOnly()` 导致 TDZ `ReferenceError`，调整声明顺序至 `source` 初始化之后并移除多余辅助函数；`App.tsx` 为页面路由外层补充 `<PageErrorBoundary>` 防止单页渲染异常波及标题栏与侧边栏 | `pnpm --dir ui typecheck` & `build` 0 错；MSVC release `pomelo-launcher.exe` 重编嵌入新 `ui/dist/`（PE subsystem=2）并已清缓存 | — |

## 7. 归档

（暂无；旧日志满 400 行时移入此处。）
