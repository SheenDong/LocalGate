# 更新日志

本文件记录 LocalGate 的用户可感知变更。格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [Semantic Versioning](https://semver.org/lang/zh-CN/)。

## [Unreleased]

### Added

- 支持多供应商、多协议模型路由与本地候选链聚合。
- 支持 Codex CLI、OpenCode、Claude CLI 和 Claude Desktop 接管计划。
- 支持 Owner 供应商、故障切换和恢复回切策略。
- 提供运行总览、请求记录、供应商验证和余额查询工作台。
- 新增 GitHub Actions CI 与 macOS DMG 发布流程。

### Changed

- 项目元数据统一为 LocalGate，并补充中英文 README 与系统架构文档。
- 历史 QA 与界面对比脚本移动到 `scripts/qa/legacy`。
- macOS DMG 构建改为对完整应用包执行 ad-hoc 签名。
- 客户端接入迁移到统一模型映射和拖拽排序工作台。
- 运行总览改为按时间范围聚合指标，入口处理分段时间轴扩展到 0–100000ms。
- 用量与余额入口暂时从主导航隐藏，页面实现保留用于后续启用。

## [0.1.0]

### Added

- 首个可体验版本。
- 本地 OpenAI 兼容与 Anthropic 兼容入口。
- 供应商管理、模型发布、客户端接入与本地请求记录。
