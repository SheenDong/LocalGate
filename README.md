<div align="center">

<img src="assets/logo/localgate-logo.svg" width="72" alt="LocalGate Logo" />

<h1>LocalGate</h1>

<p><strong>一个客户端，接通所有模型供应商；一次接管，任务不因单点故障中断。</strong><br/>LocalGate 是本地优先的 AI 模型网关：客户端保持稳定，供应商、候选链和 Owner 策略由网关统一调度。当前版本提供 macOS Apple Silicon 安装包。</p>

<p>
  <a href="README.en.md">English</a>
  · <a href="#安装">下载安装包</a>
  · <a href="docs/ARCHITECTURE.md">架构说明</a>
</p>

<img src="assets/readme/overview.png" width="960" alt="LocalGate 运行总览界面" />

</div>

## 核心亮点

LocalGate 的关键价值，是让一个客户端同时接入并使用多个供应商的模型；当同一模型存在多个供应商时，上游异常会自动转移，Owner 恢复后也会自动回切。针对 Codex 非官方订阅无法使用托管生图工具的场景，LocalGate 还提供本机 MCP 生图服务。

### 一个客户端，同时使用多个供应商

你可以在 Codex 中同时发布并使用不同供应商的模型：

| 模型 | 上游供应商 |
| --- | --- |
| DeepSeek | 供应商 A |
| GLM | 供应商 B |
| GPT | 供应商 C |

客户端仍然只配置一次 LocalGate。选择模型后，LocalGate 负责把请求路由到对应供应商，不需要为每个模型改写客户端配置。

### 同一模型多供应商，异常时自动转移

同一个模型也可以由多个供应商共同提供：

| 模型 | 候选链 |
| --- | --- |
| GPT | 供应商 C → 供应商 A → 供应商 B |

当供应商 C 临时失败、限流或验证异常时，LocalGate 会按候选链自动切到下一个可用供应商，任务不中断，客户端也不需要重新配置。

### Owner 机制：主力供应商优先，恢复后自动回切

你可以为候选链中的第一优先级供应商开启 Owner：

- Owner 状态正常时，请求始终优先路由到 Owner；
- Owner 异常时，自动降级到其他候选供应商；
- Owner 恢复后，再自动回切到 Owner。

### Codex MCP 生图

Codex 接管 LocalGate 时，会同时注入本机 `localgate_images` MCP 服务：

- 工具名固定为 `generate_image`，模型固定为 `gpt-image-2`；
- 供应商继续复用现有 OpenAI 兼容供应商配置，只需声明 `OpenAI Image Generation` 能力；
- 生图请求沿用供应商优先级、代理策略、API Key 加密存储和候选链故障转移；
- 生成结果保存为本地图片文件，MCP 返回 Markdown 本地路径，Codex 客户端可直接内联查看；
- 供应商 API Key 不会写入 Codex 配置，也不会把大体积 base64 图片塞进模型上下文。

## 为什么需要 LocalGate？

如果你同时使用 Codex、OpenCode、Claude Code、Claude Desktop 等工具，又接入了多个模型供应商，很快会遇到这些问题：

| 常见痛点 | LocalGate 的解法 |
| --- | --- |
| 每个客户端都要单独配置 Base URL、API Key 和模型，重复且容易出错 | 客户端只指向统一的 OpenAI 或 Anthropic 兼容入口，供应商配置集中在 LocalGate 管理 |
| 某个供应商临时失败、限流或验证异常，当前任务直接中断 | 相同模型可配置候选链，上游失败时自动降级到后续供应商 |
| 希望优先使用官方或某个主力供应商，又不想失败后一直卡住 | Owner 供应商可用时优先使用，恢复后自动回切 |
| 切换客户端配置前担心误改或无法恢复 | 接管前生成配置计划，确认后才写入，并保留原始配置校验信息 |
| 出错时只能看客户端报错，不知道请求最终去了哪里 | 请求记录展示协议、模型、供应商、状态、延迟和请求 ID |
| 供应商能力和可用状态分散，难以快速判断 | 供应商页集中展示启用、验证和协议能力，总览汇总运行状态 |

简而言之，LocalGate 把「客户端怎么配置」和「上游实际怎么调用」解耦：客户端保持稳定，路由策略由网关统一调整。

## 界面预览

以下截图均来自当前版本的真实界面。

<table>
  <tr>
    <td width="50%">
      <img src="assets/readme/overview.png" alt="LocalGate 运行总览界面" />
      <p align="center"><sub>运行总览呈现请求量、成功率与首字延迟</sub></p>
    </td>
    <td width="50%">
      <img src="assets/readme/providers.png" alt="LocalGate 供应商管理界面" />
      <p align="center"><sub>统一管理 OpenAI 兼容与 Anthropic 兼容供应商</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="assets/readme/clients.png" alt="LocalGate 客户端接入界面" />
      <p align="center"><sub>查看客户端接管状态、角色映射和模型调用优先级</sub></p>
    </td>
    <td width="50%">
      <img src="assets/readme/requests.png" alt="LocalGate 请求记录界面" />
      <p align="center"><sub>按请求检查路由结果、Token、延迟与状态</sub></p>
    </td>
  </tr>
</table>

## 核心特性

### 多供应商接入

- 支持配置多个 OpenAI 兼容或 Anthropic 兼容供应商；
- 支持自定义 Base URL、完整 URL、API Key、官网 Logo 和系统代理策略；
- 供应商接入优先校验供应商地址与 API Key；连接验证模型可选，单个模型不可用、限流或目录暂时读取失败不会阻断供应商接入；
- 支持 OpenAI Responses、Chat Completions、OpenAI Image Generation 和 Anthropic Messages 能力声明；
- 供应商配置、请求记录和模型目录保存在本地。

### 客户端接管

LocalGate 可以生成客户端接管配置，减少手工修改环境变量或配置文件的成本：

- Codex CLI；
- OpenCode；
- Claude CLI；
- Claude Desktop。

接管前会生成计划并保留原始配置校验信息，用户确认后才会写入。每个客户端可选择发布到本地的模型映射。

客户端发布不再强制要求模型当前可用；待验证或不可用模型也能发布，界面会继续显示可用供应商数量和风险状态，便于你自行判断是否使用。

### Codex MCP 生图

`v0.1.0` 之后新增本机生图网关：

- Codex 接管时自动注入 `localgate_images` MCP；
- 工具参数支持 `prompt`、`size`、`quality` 和 `output_format`；
- 上游请求使用 OpenAI Images 兼容格式；
- 每次生成一张图片，成功后保存到本机，并由 Codex 通过本地路径直接渲染；
- 图片元数据与请求生命周期记录保存在本地 SQLite，方便排障；
- 第一版不支持图片编辑、局部重绘、参考图输入和批量生成。

### 模型路由

- 相同模型 ID 会在客户端侧聚合为一个模型；
- 同一模型可关联多个供应商候选；
- 供应商支持排序，排序结果决定默认调用优先级；
- Owner 开关只对第一优先级供应商生效；
- Owner 供应商可用时优先使用该供应商；
- 上游失败时可自动切到后续候选；
- 可重试失败进入 5 分钟冷却，冷却结束后通过真实请求重新探测；
- Owner 供应商恢复后可自动回切。

### 运行可观测

- 运行总览展示请求量、模型分布、延迟区间、供应商首响和 Token 趋势；
- 网关延迟支持最近 1 小时、6 小时、12 小时、1 天、1 周和 1 月 6 档范围，内部统一按分钟换算；
- 「入口处理」只统计 LocalGate 本地处理耗时；「服务商首响」单独统计上游首响应，两者不再混用同一口径；
- 请求记录可查看协议、模型、供应商、状态、延迟和请求 ID；
- Router 状态同步显示在窗口侧边栏和菜单栏托盘。

### 余额查询

- 支持为供应商配置余额查询；
- 支持内置接口和自定义脚本两类方式；
- 查询结果按币种展示，不跨币种强行合并；
- 余额查询与路由健康互相独立，余额失败不会误判供应商不可用。

## 本地入口

LocalGate 默认监听以下本地地址：

| 协议 | 默认地址 |
| --- | --- |
| OpenAI 兼容 | `http://127.0.0.1:8317` |
| Anthropic 兼容 | `http://127.0.0.1:8318` |

客户端只需要指向对应本地入口，不需要直接保存每个供应商的真实地址。

## 安装

### 下载安装包

前往 [GitHub Releases](../../releases) 下载最新 macOS Apple Silicon 安装包：

- `LocalGate_<版本>_aarch64.dmg`
- `SHA256SUMS`

安装方式：

1. 打开 DMG；
2. 将 `LocalGate.app` 拖入 `Applications`；
3. 从启动台或应用程序目录启动。

当前构建使用 ad-hoc 签名，未经过 Apple notarization。如果 macOS 提示无法验证开发者，可以在首次启动时使用右键菜单选择“打开”，或在“系统设置 > 隐私与安全性”中确认仍要打开。

> 安全提示：请始终从本仓库的 GitHub Releases 下载安装包，并核对 SHA-256 后安装。

### 通过 Tag 自动发布

维护者推送 `v*.*.*` 形式的 tag 后，GitHub Actions 会构建 DMG 并发布到 GitHub Releases：

```bash
git tag v0.1.1
git push origin v0.1.1
```

### 从源码构建

macOS 构建需要：

- Node.js 20 或更高版本；
- Rust stable；
- Xcode Command Line Tools。

执行以下命令：

```bash
npm ci
npm run tauri build
```

构建产物：

```text
src-tauri/target/release/bundle/macos/LocalGate.app
src-tauri/target/release/bundle/dmg/LocalGate_<版本>_aarch64.dmg
```

如需只构建 `.app`，可执行：

```bash
npm run tauri build -- --bundles app
```

## 本地开发

安装依赖并启动开发模式：

```bash
npm ci
npm run tauri dev
```

常用命令：

```bash
npm run typecheck       # TypeScript 检查
npm test                # 前端测试
npm run build           # 前端生产构建
npm run rust:fmt        # Rust 格式检查
npm run rust:test       # Rust 测试
```

系统架构与模块边界见 [ARCHITECTURE.md](docs/ARCHITECTURE.md)。

## 目录结构

```text
.
├── docs/design                 # UI 设计系统、原型与设计记录
├── src                         # React 前端
│   ├── app                     # 应用外壳、导航和路由
│   ├── components              # 通用 UI 组件
│   ├── features                # 页面与领域功能
│   ├── lib                     # Tauri 命令封装与类型契约
│   └── styles                  # 设计 token 与全局样式
├── src-tauri                   # Rust 桌面应用与 Router Core
│   ├── src/commands            # Tauri IPC 层
│   ├── src/domain              # 供应商与路由模型
│   ├── src/router              # 本地网关、健康状态与转发
│   ├── src/clients             # 客户端接管计划
│   ├── src/storage             # 本地配置、模型目录与请求存储
│   └── tests                   # Rust 集成测试
├── scripts/qa/legacy           # 历史 QA 与界面对比脚本
└── .github/workflows           # CI 与发布工作流
```

## 隐私与数据

- 供应商配置、模型目录、请求记录、图片记录和余额设置保存在本地；
- 在 macOS 上，API 凭据使用系统 Keychain 加密保存；
- MCP 生成图片保存到本机应用数据目录，删除图片记录时同步删除本地文件；
- Router 请求只发送到用户配置的供应商地址；
- 余额查询只访问显式配置的接口或脚本目标；
- LocalGate 不会向作者控制的服务器发送 API Key、请求正文或遥测数据。

## 贡献

提交 Issue 或 Pull Request 前，请先阅读 [CONTRIBUTING.md](docs/CONTRIBUTING.md)。请保持变更聚焦、按需更新测试，并保留简体中文界面文案。

## 安全

请通过 [SECURITY.md](docs/SECURITY.md) 报告安全问题，不要在公开 Issue 中发布敏感细节。

## 许可证

本项目基于 [MIT License](LICENSE) 发布。
