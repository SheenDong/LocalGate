# 贡献指南

感谢参与 LocalGate 项目。为了让改动更容易评审，请遵循以下约定。

## 开发环境

- Node.js 20 或更高版本；
- Rust stable；
- macOS 构建还需要 Xcode Command Line Tools。

安装依赖：

```bash
npm ci
```

## 开发流程

1. 在 issue 或讨论中确认问题与方案；
2. 从最新开发分支创建功能分支；
3. 保持提交小而聚焦，避免混入无关格式化；
4. 补充或更新必要的测试；
5. 运行验证；
6. 使用简体中文描述变更和 UI 文案。

建议的分支命名：

```text
feat/<功能名>
fix/<缺陷名>
docs/<文档名>
```

## 提交信息

使用 Conventional Commits 风格：

```text
feat: 支持 Owner 供应商恢复回切
fix: 修复输入框聚焦样式
docs: 补充安装说明
test: 补充模型路由候选链测试
```

## 本地验证

前端验证：

```bash
npm test
npm run build
```

Rust 验证：

```bash
cd src-tauri
cargo fmt --all -- --check
cargo test
```

如果修改了 UI，还需要在真实 Tauri 窗口中检查最小、默认和宽屏尺寸下的布局与交互。

## UI 约定

- 所有可见界面文案使用简体中文，品牌名、协议路径、模型 ID、代码和命令保留原文；
- 遵循 `docs/design/localgate-ui-design-system.md` 的颜色、层级、状态和布局规则；
- 不要在页面局部引入未确认的新颜色、新组件变体或硬编码样式；
- 共享应用外壳负责导航、拖拽区、页面滚动和全局覆盖层。

## Pull Request 要求

- 说明解决的问题、主要变更和验证方式；
- 如果涉及 UI，请附上截图或录屏；
- 如果影响路由、协议或存储结构，请说明兼容性和迁移方式；
- 不要提交密钥、真实 API 响应、个人信息或本机构建产物。
