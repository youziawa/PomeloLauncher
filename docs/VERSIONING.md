# PomeloLauncher 版本号与发布规范（Versioning & Release Policy）

PomeloLauncher 严格遵循 **[语义化版本 2.0.0（SemVer 2.0.0）](https://semver.org/lang/zh-CN/)**，并与内置自动更新器（`crates/pomelo-core/src/updater.rs`）及 GitHub Actions 三平台自动发布流水线（`.github/workflows/release.yml`）保持 100% 对齐。

---

## 1. 版本号格式

- **应用清单版本号**：`MAJOR.MINOR.PATCH` 或 `MAJOR.MINOR.PATCH-PRERELEASE`（例如 `0.1.0`、`0.2.0-beta.1`、`1.0.0`）
- **Git 标签（Tag）格式**：统一带小写 `v` 前缀，即 `vMAJOR.MINOR.PATCH` 或 `vMAJOR.MINOR.PATCH-PRERELEASE`（例如 `v0.1.0`、`v0.2.0-rc.1`）

### 递增规则

| 阶段 | 位次 | 递增条件 | 示例 |
| :--- | :--- | :--- | :--- |
| **公开预览期（`0.x.y`）** | `MINOR` | 新增重要功能模块、较大交互升级或数据结构迁移 | `0.1.0` → `0.2.0` |
| **公开预览期（`0.x.y`）** | `PATCH` | 缺陷修复、性能优化、文案/翻译修补、规则库同步 | `0.1.0` → `0.1.1` |
| **正式发布期（`>= 1.0.0`）** | `MAJOR` | 不向后兼容的配置/目录/架构重大变更 | `1.x.y` → `2.0.0` |
| **正式发布期（`>= 1.0.0`）** | `MINOR` | 向下兼容的功能新增与体验增强 | `1.0.0` → `1.1.0` |
| **正式发布期（`>= 1.0.0`）** | `PATCH` | 向下兼容的 Bug 修复与安全补丁 | `1.1.0` → `1.1.1` |

> 首版公开可用版本从 **`v0.1.0`** 起步。

---

## 2. 预发布标识与更新通道映射

启动器内置「稳定版（Stable）」与「测试版（Beta）」双通道自动更新，版本号优先级完全遵循 SemVer 2.0.0：

- **正式版（Stable 通道）**：不含 `-` 后缀，例如 `v0.1.0`、`v0.2.0`。GitHub Release 取消勾选 *Pre-release*。
- **预发布版（Beta 通道）**：使用 `-alpha.N`、`-beta.N` 或 `-rc.N` 后缀，例如 `v0.2.0-beta.1`、`v0.2.0-rc.1`。GitHub Release 勾选 *Pre-release*。
- **优先级顺序**：`0.2.0-alpha.1 < 0.2.0-beta.1 < 0.2.0-beta.2 < 0.2.0-beta.10 < 0.2.0-rc.1 < 0.2.0`（纯数字段按数值比较，正式版始终高于同号预发布版）。

---

## 3. 版本号同步清单（必须完全一致）

每次发版前，以下 **4 处清单文件**中的版本号必须保持完全一致（不带 `v` 前缀）：

1. `Cargo.toml`（`[workspace.package].version`）
2. `apps/desktop/Cargo.toml`（`[package].version`）
3. `apps/desktop/tauri.conf.json`（`version`）
4. `apps/frontend/package.json`（`version`）

> `.github/workflows/release.yml` 在构建前会自动执行 `Verify Tag Matches Manifest Versions` 强校验；若 Tag 与任意一处清单版本号不一致，流水线将直接失败拦截，防止自动更新器陷入死循环。

---

## 4. 标准发布流程

```bash
# 1. 同步更新上述 4 处版本号，并运行全量验证
pnpm --dir apps/frontend typecheck
pnpm --dir apps/frontend build
cargo test --workspace

# 2. 提交版本变更
git commit -m "chore(release): prepare v0.1.0"

# 3. 创建附注标签并推送，自动触发三平台 Release 构建
git tag -a v0.1.0 -m "Release v0.1.0"
git push origin main --tags
```

推送 `v*` 标签后，GitHub Actions 将自动并行构建并发布以下产物至 GitHub Release：
- `pomelo-launcher-windows-x64.exe`（Windows x64 单文件便携版）
- `pomelo-launcher-macos-aarch64.dmg`（macOS Apple Silicon 安装镜像）
- `pomelo-launcher-linux-x64.AppImage` 与 `pomelo-launcher-linux-x64.deb`（Linux x64）
- `SHA256SUMS.txt`（全平台统一 SHA-256 校验清单，供自动更新器热替换校验）
