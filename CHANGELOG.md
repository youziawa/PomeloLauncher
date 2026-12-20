# 更新日志

本文件记录 PomeloLauncher 所有面向用户的显著变更，格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [语义化版本](https://semver.org/lang/zh-CN/)。

- 仅记录**用户可感知**的新增（Added）、变更/优化（Changed）、修复（Fixed）与移除（Removed）；纯内部重构、代码拆分与自动同步提交不写入本文件。
- 每次发版时，将 `## [Unreleased]` 改名为 `## [版本号] - YYYY-MM-DD`，并在顶部重新留空一个 `## [Unreleased]`。

## [Unreleased]

### Added
- 遵循 Minecraft EULA，新增微软正版账号前置验证：首次使用需先验证正版账号后，才能添加或使用离线模式、外置登录与启动游戏（代理、语言、网络诊断及正版登录不受限制）。

### Changed
- 全新改版主页布局：左侧升级为多姿态 3D 角色启动舞台（头顶紧凑账户胶囊与下拉切换列表、5 种平滑插值姿态且点击换姿势、脚底启动按钮）；右侧升级为弧形轮盘式实例选择器（滚轮平滑滚动、未选中卡片弧线半虚化、支持手动列表沿最短路径快速平滑转至目标实例）。

### Fixed
- 修复游戏拉起后若 JVM 首次日志输出晚于 1.4 秒，迟到的进度事件导致主页一直停留在「启动中」而未切换为「结束游戏」的问题。
- 修复 NeoForge 1.21+（如 All the Mods 10 等整合包）实例被误识别为 Forge 导致模组列表全部显示「加载器不匹配」的问题，并支持自动自愈已误写为无版本号 Forge 的旧实例元数据。
- 修复首页实例卡片「详情」按钮仅跳转到实例列表而未直达该实例设置页的问题。
- 修复全局游戏设置与实例设置中本机物理内存数值不会自动刷新的问题（页面可见时每 3 秒自动更新）。
- 修复启动器更新（及其他未知总大小文件）下载进度条长时间停留在 2% 的问题。
- 修复外部/整合包实例的灰色版本标签重复显示实例名的问题，改为识别并展示真实 Minecraft 版本（无法识别时自动隐藏重复标签）。
- 修复实例「创建时间」与「上次游玩」按 UTC 计算导致国内时区偏差 8 小时的问题。
- 修复 `servers.dat` 与 Minecraft 原版未压缩 NBT 格式不互通的问题（写入采用原版格式，读取兼容新旧两种格式）。
- 统一手动实例校验与启动前校验逻辑，修复手动校验漏查独立合并 `<id>.jar` 及 SHA-1 大小写敏感的问题。

## [0.2.1] - 2026-12-17

历史版本变更详见 [GitHub Releases](https://github.com/youziawa/PomeloLauncher/releases/tag/v0.2.1)。

## [0.2.0] - 2026-12-16

历史版本变更详见 [GitHub Releases](https://github.com/youziawa/PomeloLauncher/releases/tag/v0.2.0)。

## [0.1.0] - 2026-12-15

首个公开版本，详见 [GitHub Releases](https://github.com/youziawa/PomeloLauncher/releases/tag/v0.1.0)。
