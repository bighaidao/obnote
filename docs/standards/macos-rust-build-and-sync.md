# macOS Apple Silicon 编译降温、存储治理与上游同步规范

本文档约定 `obnote` 在 macOS Apple Silicon（ARM64）上的本地编译降温配置、磁盘空间治理、分级测试策略，以及同步上游 Winc 时的薄改名工程规范。

---

## 1. macOS Apple Silicon 编译降温与内存/磁盘优化基线

### 1.1 全局 `~/.cargo/config.toml` 推荐基线

在用户主目录 `~/.cargo/config.toml` 中配置以下基线（保留国内镜像源与 `git-fetch-with-cli = true`）：

```toml
[build]
jobs = 3

[profile.dev]
debug = false
incremental = true
split-debuginfo = "unpacked"
```

- **`[build] jobs = 3`**：在 4P+4E 的 8 核 Apple Silicon 上限制并行 `rustc` / 链接器进程数，避免 `winc-app` 等大 crate 链接期吃满全部性能核导致持续发烫与内存飙升。
- **`[profile.dev] incremental = true`**：**严禁设为 `incremental = false`**。关闭增量编译会导致每次微小改动都触发整个 crate 全量重编，是本地开发持续发烫的首要元凶。
- **`split-debuginfo = "unpacked"` 与 `debug = false`**：macOS 下避免 `dsymutil` 反复打包调试符号，减少磁盘 I/O 与体积膨胀。
- **不建议单仓迭代使用 `sccache`**：`sccache` 与 `incremental = true` 互斥，单仓高频改代码时开启 `incremental = true` 的热缓存收益远高于 `sccache`。

### 1.2 `Cargo.toml` 三档 Profile 分工

| Profile | 核心参数 | 适用场景 |
| :--- | :--- | :--- |
| `dev` | `debug = "line-tables-only"`；依赖 `package."*"` 开 `opt-level = 2`，自有 crate 保持 `0` | 日常编码、单测与交互试跑（首次拉新依赖会一次性 `-O2` 编译，命中 `target/debug` 缓存后增量极快） |
| `release-fast` | `inherits = "release"`、`lto = "thin"`、`codegen-units = 16` | **本地低发热快速 Release 构建与 `.app` 试装**（`cargo build --profile release-fast --bin obnote`），避免单核/全程序 `fat` LTO 长时间满载 |
| `release` | `opt-level = 2`、`lto = "fat"`、`codegen-units = 1`、`strip = true`、`panic = "abort"` | **仅限正式发版 `.dmg` 打包与体积/性能最终基准验证** |

### 1.3 `target/` 存储治理

- **按需清理冷产物**：定期执行 `rm -rf target/doc target/release` 释放 ~1 GB 空间。
- **保留 `target/debug` 热缓存**：切勿盲目执行 `cargo clean`——清空 `target/debug` 会迫使 `cpui-render`、`icu_segmenter`、`regex-automata` 等所有依赖重新以 `opt-level = 2` 编译，既耗电又发烫。

### 1.4 macOS 系统级提速设置

- 打开 **系统设置 → 隐私与安全性 → 开发者工具**，将当前使用的终端应用（如 `Otty` / `Terminal` / `iTerm2`）加入白名单，跳过每次重新编译二进制后的 Gatekeeper / XProtect 扫描开销。

---

## 2. 分级测试验证规范

为避免每次小改动都触发 `winc-app` 1,996 个快照/交互用例的 CPU 光栅化压测，测试按变更范围分级执行：

1. **日常改代码（受影响 crate 精准测试）**：
   - 仅运行改动直接涉及的 crate，并限制线程数降温：
     ```bash
     cargo test -p winc-kb -p winc-plugin -- --test-threads=1
     ```
   - 涉及 `winc-app` 局部模块时可加关键字过滤：
     ```bash
     GIT_CONFIG_GLOBAL=/dev/null cargo test -p winc-app <过滤词> -- --test-threads=1
     ```
2. **合并上游、跨 crate 重构或发版前（全量门禁）**：
   - 依次串行执行静态检查、核心 crate 测试与完整应用层测试（禁止多条 `cargo` 命令并行）：
     ```bash
     cargo clippy --workspace --all-targets -- -D warnings
     cargo test -p winc-config -p winc-preview -p winc-search -p winc-editor -p winc-plugin -p winc-kb -- --test-threads=2
     GIT_CONFIG_GLOBAL=/dev/null cargo test -p winc-app -- --test-threads=2
     ```

---

## 3. Winc 上游同步与薄改名防踩坑规范

1. **优先全量 3-way merge 目标 Tag**：
   - 当上游包含跨架构重构（例如 `winc-render` 迁移至外部 `cpui-render` / `cpui-icons`、`crates/winc-search` 拆出、`NoticeKind` 改造）时，直接 `git merge <upstream-tag>` 远胜逐条 `cherry-pick`——可完整保留 git 合并基线，避免手工回溯半棵重构树。
2. **合并前隔离本地 WIP**：
   - 若工作区存在尚未提交的本地开发（如 `winc-kb` / `winc-plugin`），**严禁在脏工作树上直接 merge 上游**。
   - 标准流程：先将 WIP 封存提交到独立 `wip/*` 分支 → 从 `main` 切出干净的 `upgrade/*` 分支合入上游并通过全量测试 → 再将 `wip/*` cherry-pick / 移植到新基线。
3. **协议与版本号合规**：
   - Winc 自 `v0.2.0` 起已由 Apache-2.0 变更为 `GPL-3.0-or-later`；同步时必须完整保留上游 `LICENSE`、`NOTICE`（含 CPUI Apache-2.0 及第三方 MIT 声明）与 `Cargo.toml` 的 `license = "GPL-3.0-or-later"`。
   - 根目录 `VERSION` 始终维持 `obnote` 自身版本号（如 `1.1.0`），切勿被上游 `0.2.x` 覆盖。
4. **慎做“过度裁剪”**：
   - **`winc-syntax` 离线 DFA**：词法规则已离线预编译为 `rules.bin`（427 KB），**没有 `build.rs`**，日常编译期零额外发热，且被 Markdown 代码块高亮共用，必须保留。
   - **`winc-pty`（终端）与 SSH 远程模块**：未打开时运行期占 **0 MB** 内存，且与 `layout` / `tabs` / `winc-backend` / 快照测试深度耦合，保持静默可关闭即可，切勿硬删以免破坏薄改名同步能力。
