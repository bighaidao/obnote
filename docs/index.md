# obnote 文档索引

`docs/` 采用 MECE 单向分类结构组织项目文档，各目录职责不重叠：

```text
docs/
├── requirements/    # 业务要什么？界面长什么样？
├── architecture/    # 系统怎么搭？数据怎么存？接口怎么定？
├── troubleshooting/ # 出了什么 Bug？根因与修复是什么？
├── standards/       # 开发规范、测试策略、环境基线是什么？
└── index.md         # 文档总索引（本文件）
```

## 架构与演进蓝图

- [obnote 架构演进与阶段交付蓝图](architecture/obnote-blueprint.md) — 项目背景、Thin Rebrand 架构决策、阶段 0 与阶段 1A–1D 交付清单、真实资料库格式画像及阶段 2/3 路线图。
- [obnote 插件系统架构设计蓝图](architecture/plugin-system.md) — 纯 Rust 零 WebView 三层无环插件架构、`UiTree` 声明式 IR、保留式布局缓存与位掩码高性能设计、五维审查及 Phase 1–2 演进路线。

## 开发规范与环境基线

- [macOS Apple Silicon 编译降温、存储治理与上游同步规范](standards/macos-rust-build-and-sync.md) — `~/.cargo/config.toml` 降温基线、`dev` / `release-fast` / `release` 三档 Profile 分工、`target/` 存储治理、分级测试与 Winc 上游合并防踩坑规范。

## 根级协作文档

- [AGENTS.md](../AGENTS.md) — 面向人类与 AI Agent 的工程约束、Crate 分层、编译测试命令与红线。
- [README.zh-CN.md](../README.zh-CN.md) / [README.md](../README.md) — 产品介绍、特性矩阵与快速上手。
