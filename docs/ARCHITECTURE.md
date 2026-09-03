# LocalGate 系统架构

## 1. 架构目标

LocalGate 是一个本机优先的 AI 模型网关。它为桌面 AI 客户端提供稳定的 OpenAI 兼容和 Anthropic 兼容入口，把供应商选择、健康状态、优先级、故障转移和密钥管理收敛到本地。

架构遵循以下边界：

- React UI 不直接访问供应商；所有持久化和系统能力通过 Tauri command 完成。
- Router Core 独立于 UI 存在；主窗口关闭后，本地监听和转发继续运行。
- 存储层负责配置、模型目录、请求记录和凭证元数据；API Key 不与普通配置混存。
- 平台能力放在 `platform` 目录中，避免 macOS 专属实现进入通用路由逻辑。
- 客户端接管必须先生成计划，用户确认后按客户端适配器执行原子写入，并保留回滚备份。

## 2. 高层结构

```text
桌面客户端
  ├── Codex / OpenCode → http://127.0.0.1:8317
  └── Claude Code / Claude Desktop → http://127.0.0.1:8318
            │
            ▼
Router Listener → Routing Snapshot → Provider Candidates → Forwarder
            │                         │
            │                         ▼
            │                Health Registry / Probe
            ▼
Request Lifecycle / Metrics / Request Store

React UI ⇄ Tauri Commands ⇄ Config Store / Credential Store
```

## 3. 前端结构

React 前端位于 `src/`：

- `app/`：应用入口、应用外壳、导航状态和应用级测试。
- `components/`：跨页面复用的基础组件，例如对话框和页头。
- `features/`：按领域划分页面与业务组件，包括总览、供应商、客户端接入、请求记录、用量余额和设置。
- `lib/`：Tauri 命令调用与前后端共享类型契约。
- `styles/`：设计 token 与全局样式。产品 UI 必须使用 `docs/design/localgate-ui-design-system.md` 定义的语义规则。

应用外壳负责窗口拖拽区、Dock、页面滚动和全局覆盖层；路由组件只承载业务内容，不重复实现窗口框架职责。

## 4. Rust 与 Router Core

Rust 应用位于 `src-tauri/`：

- `src/commands/`：Tauri IPC 层，组织供应商、客户端接管、路由、余额、设置、总览和请求查询等操作。
- `src/domain/`：协议能力、供应商、地址和路由候选等核心模型。
- `src/router/`：
  - `listener.rs` 监听本地 OpenAI / Anthropic 入口；
  - `snapshot.rs` 根据启用供应商、协议、模型 ID 和优先级生成候选链；
  - `forwarder.rs` 转发请求并处理响应前失败转移；
  - `health_registry.rs` 记录冷却与恢复状态；
  - `runtime.rs` 和 `control.rs` 负责运行时生命周期。
- `src/storage/`：SQLite 配置与请求存储、加密凭证存储和余额配置。
- `src/network/`：统一出站 HTTP 客户端、供应商级 Direct / System 代理策略和代理快照。
- `src/balance/`：余额调度器、模板、自定义 HTTP 与脚本查询适配器。
- `src/clients/`：Codex、OpenCode、Claude CLI 和 Claude Desktop 的接管计划与备份适配器。
- `src/platform/`：生命周期、请求事件桥接和 macOS 托盘等平台实现。
- `tests/`：路由候选链、协议行为、代理策略和客户端接管的集成测试。

## 5. 关键数据流

### 5.1 配置与接管

1. UI 通过 Tauri command 读取或保存供应商。
2. `commands/providers` 校验草稿，并把供应商、端点、模型和验证状态写入 `storage/config_store`。
3. API Key 交由加密凭证存储处理，配置库不保存明文密钥。
4. 客户端接管先构造可审阅计划；用户确认后，由 `clients/` 适配器执行原子替换并保留备份。

### 5.2 模型路由

1. 客户端请求进入协议对应的本地端口。
2. Router 生成当前配置快照，并按协议与精确模型 ID 找到候选供应商。
3. 候选链按供应商优先级和稳定顺序排序，同时过滤不可用或冷却中的端点。
4. 响应流开始前发生失败时，请求尝试下一候选；响应流开始后的行为受上游协议和当前转发状态限制。
5. 请求生命周期与指标进入请求存储和 UI 事件流。

### 5.3 可观测与余额

- 运行总览消费 Router 快照、健康状态和请求生命周期事件。
- 请求记录页从本地请求存储分页查询，支持客户端、供应商和模型筛选。
- 余额调度器按配置周期查询，结果独立于路由健康，避免余额接口失败误判上游不可用。

## 6. 兼容性说明

以下历史标识仍保留兼容，不改写用户已有文件和客户端可观察契约：

- 接管备份扩展名：`.llm-router.bak`；
- 请求头：`x-llm-router-request-id`。

新的项目元数据、包名和文档统一使用 LocalGate。

## 7. 构建与验证

```bash
npm install
npm run typecheck
npm test
npm run build

npm run rust:fmt
npm run rust:test

# macOS 应用
npm run tauri build
```

UI 改动还必须在真实 Tauri 窗口中验证 `1000x600`、`1280x800` 和 `1600x1000`，并遵循 `docs/design/localgate-ui-design-system.md`。
