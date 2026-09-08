import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { BalanceQueryConfig, ProviderEndpointInspection, ProviderSummary } from "../../lib/contracts";
import { ProviderEditor } from "./ProviderEditor";

const existingProvider: ProviderSummary = {
  id: "provider-input",
  name: "INPUT",
  enabled: true,
  hasApiKey: true,
  protocols: ["OpenAi"],
  health: "Unknown",
  endpoints: [
    { protocol: "OpenAi", baseUrl: "https://ai.input.im", priority: 1, enabled: true },
  ],
  models: [
    { protocol: "OpenAi", id: "gpt-5", source: "discovered" },
    { protocol: "OpenAi", id: "gpt-5-mini", source: "discovered" },
  ],
  validationModels: [{ protocol: "OpenAi", modelId: "gpt-5-mini" }],
  websiteUrl: "https://input.im",
  baseUrl: "",
  fullUrl: false,
  useSystemProxy: false,
  logoState: "Missing",
  logoVersion: null,
  capabilityValidations: [],
  missingCapabilities: [],
};

function fillNewProvider() {
  fireEvent.change(screen.getByLabelText("供应商名称"), { target: { value: "官方 API" } });
  fireEvent.change(screen.getByLabelText("API Key"), { target: { value: "sk-secret" } });
  fireEvent.change(screen.getByLabelText("OpenAI API 地址（可选）"), { target: { value: "https://api.example.com/v1" } });
}

async function addManualModel(protocolLabel: "OpenAI" | "Anthropic", modelId: string) {
  fireEvent.click(screen.getByRole("button", { name: `配置 ${protocolLabel} 接入模型` }));
  fireEvent.click(await screen.findByRole("tab", { name: "自定义模型" }));
  fireEvent.change(screen.getByRole("textbox", { name: "自定义模型 ID" }), { target: { value: modelId } });
  fireEvent.click(screen.getByRole("button", { name: "添加" }));
  fireEvent.click(screen.getByRole("button", { name: "应用选择" }));
}

describe("供应商编辑器", () => {
  beforeEach(() => {
    const host = document.createElement("div");
    host.id = "app-overlay-host";
    document.body.append(host);
  });

  afterEach(() => {
    document.getElementById("app-overlay-host")?.remove();
  });

  it("在身份字段和协议卡之间显示默认关闭的网络策略行并回填保存值", () => {
    const { container, unmount } = render(<ProviderEditor />);
    const networkPolicy = screen.getByLabelText("使用系统代理");
    const policyRow = container.querySelector(".provider-network-policy");
    const apiKeyRow = container.querySelector(".provider-api-key-row");
    const endpointGrid = container.querySelector(".provider-endpoint-grid");

    expect(networkPolicy).not.toBeChecked();
    const policyState = policyRow!.querySelector(".provider-network-policy__control > span:first-of-type")!;
    const policyTrack = policyRow!.querySelector(".provider-switch-track");
    expect(policyState).toBeVisible();
    expect(policyState.compareDocumentPosition(policyTrack!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(apiKeyRow!.compareDocumentPosition(policyRow!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(policyRow!.compareDocumentPosition(endpointGrid!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();

    unmount();
    render(<ProviderEditor provider={{ ...existingProvider, useSystemProxy: true }} />);
    expect(screen.getByLabelText("使用系统代理")).toBeChecked();
    expect(screen.getByText("已开启")).toBeVisible();
  });

  it("切换代理策略不关闭协议、不清除验证状态且不关闭余额查询", async () => {
    const onReadBalanceConfig = vi.fn().mockResolvedValue({
      providerId: existingProvider.id,
      queryScript: "({ request: { url: '{{baseUrl}}/credits', method: 'GET' }, extractor() { return { isValid: true, remaining: 1, unit: 'USD' }; } })",
      timeoutSeconds: 10,
      enabled: true,
      intervalMinutes: 30,
    });
    render(<ProviderEditor onReadBalanceConfig={onReadBalanceConfig} provider={existingProvider} />);

    await waitFor(() => expect(screen.getByLabelText("启用余额查询")).toBeChecked());
    fireEvent.click(screen.getByLabelText("使用系统代理"));

    expect(screen.getByLabelText("启用 OpenAI 协议")).toBeChecked();
    expect(screen.queryByText("连接已验证")).not.toBeInTheDocument();
    expect(screen.getByLabelText("启用余额查询")).toBeChecked();
    expect(screen.getByText("草稿 · 未保存")).toBeVisible();
  });

  it("修改 API Key 和公共请求地址时保持余额查询开启", async () => {
    const onReadBalanceConfig = vi.fn().mockResolvedValue({
      providerId: existingProvider.id,
      queryScript: "({ request: { url: '{{baseUrl}}/credits', method: 'GET' }, extractor() { return { isValid: true, remaining: 1, unit: 'USD' }; } })",
      timeoutSeconds: 10,
      enabled: true,
      intervalMinutes: 30,
    });
    render(<ProviderEditor
      onReadApiKey={vi.fn().mockResolvedValue("sk-saved")}
      onReadBalanceConfig={onReadBalanceConfig}
      provider={existingProvider}
    />);

    await waitFor(() => expect(screen.getByLabelText("启用余额查询")).toBeChecked());
    fireEvent.change(screen.getByLabelText("API Key"), { target: { value: "sk-changed" } });
    expect(screen.getByLabelText("启用余额查询")).toBeChecked();
    fireEvent.change(screen.getByLabelText("公共请求地址"), { target: { value: "https://changed.example.com/v1" } });
    expect(screen.getByLabelText("启用余额查询")).toBeChecked();
  });

  it("模型发现、协议校验、余额验证和保存均使用当前代理策略", async () => {
    const model = { protocol: "OpenAi", id: "Model-X", source: "discovered" } as const;
    const onDiscover = vi.fn().mockResolvedValue([model]);
    const onInspect = vi.fn().mockResolvedValue({
      models: [model],
      discoveryError: null,
      probes: [{ capability: "openai_responses", modelId: "Model-X", status: "success", statusCode: 200, latencyMs: 8, message: "能力验证成功" }],
    });
    const onValidateBalance = vi.fn().mockResolvedValue({ amount: "12", unit: "USD", statusCode: 200, latencyMs: 8 });
    const onSaved = vi.fn();
    render(<ProviderEditor onDiscover={onDiscover} onInspect={onInspect} onSaved={onSaved} onValidateBalance={onValidateBalance} />);
    fillNewProvider();
    fireEvent.click(screen.getByLabelText("使用系统代理"));

    fireEvent.click(screen.getByRole("button", { name: "配置 OpenAI 接入模型" }));
    await waitFor(() => expect(onDiscover).toHaveBeenCalledWith(
      "OpenAi",
      "https://api.example.com/v1",
      false,
      true,
      "sk-secret",
      undefined,
    ));
    fireEvent.click(await screen.findByRole("checkbox", { name: /Model-X/ }));
    fireEvent.click(screen.getByRole("button", { name: "应用选择" }));
    fireEvent.click(screen.getByLabelText("启用 OpenAI 协议"));
    await waitFor(() => expect(screen.getByLabelText("启用 OpenAI 协议")).toBeChecked());
    expect(onInspect).toHaveBeenCalledWith(expect.objectContaining({ useSystemProxy: true }));

    fireEvent.click(screen.getByLabelText("启用余额查询"));
    await waitFor(() => expect(screen.getByLabelText("启用余额查询")).toBeChecked());
    expect(onValidateBalance).toHaveBeenCalledWith(
      null,
      "",
      true,
      expect.objectContaining({ enabled: false }),
      "sk-secret",
    );

    fireEvent.click(screen.getByRole("button", { name: "保存供应商" }));
    await waitFor(() => expect(onSaved).toHaveBeenCalledWith(expect.objectContaining({
      draft: expect.objectContaining({ useSystemProxy: true }),
      balanceDraft: expect.objectContaining({ enabled: true }),
    })));
  });

  it("在 API Key 同行增加公共地址并允许协议继承", async () => {
    const onSaved = vi.fn();
    const { container } = render(<ProviderEditor onSaved={onSaved} />);
    fillNewProvider();
    fireEvent.change(screen.getByLabelText("官网地址"), { target: { value: "https://www.google.com/about" } });

    expect(container.querySelector(".provider-identity-grid")).toContainElement(screen.getByLabelText("供应商名称"));
    expect(container.querySelector(".provider-identity-grid")).toContainElement(screen.getByLabelText("官网地址"));
    expect(container.querySelector(".provider-api-key-row")).toContainElement(screen.getByLabelText("API Key"));
    expect(container.querySelector(".provider-api-key-row")).toContainElement(screen.getByLabelText("公共请求地址"));
    expect(screen.getByLabelText("完整 URL")).not.toBeChecked();
    fireEvent.click(screen.getByLabelText("完整 URL"));
    expect(screen.getByLabelText("完整 URL")).toBeChecked();
    expect(screen.getByLabelText("OpenAI API 地址（可选）")).toHaveAttribute("placeholder", "留空则继承公共请求地址");
    fireEvent.click(screen.getByRole("button", { name: "保存供应商" }));

    await waitFor(() => expect(onSaved).toHaveBeenCalledWith(expect.objectContaining({
      draft: expect.objectContaining({ websiteUrl: "https://www.google.com/about" }),
      balanceDraft: expect.objectContaining({
        enabled: false,
        intervalMinutes: 30,
        queryScript: expect.stringContaining("{{baseUrl}}/user/balance"),
      }),
    })));
  });

  it("将余额查询渲染为供应商基础配置的同级独立卡片", () => {
    const { container } = render(<ProviderEditor />);
    const stage = container.querySelector(".provider-editor__stage");
    const balanceCard = screen.getByRole("region", { name: "余额查询配置" });

    expect(stage).not.toContainElement(balanceCard);
    expect(balanceCard).toHaveClass("provider-balance-card");
  });

  it("阻止保存非 HTTP(S) 官网地址", () => {
    const onSaved = vi.fn();
    render(<ProviderEditor onSaved={onSaved} />);
    fillNewProvider();
    fireEvent.change(screen.getByLabelText("官网地址"), { target: { value: "file:///tmp/logo.png" } });
    fireEvent.click(screen.getByRole("button", { name: "保存供应商" }));

    expect(screen.getByRole("alert")).toHaveTextContent("请输入有效的 HTTP(S) 官网地址");
    expect(onSaved).not.toHaveBeenCalled();
  });

  it("新增时协议默认关闭，配置字段可编辑且配置不完整时不可开启", () => {
    render(<ProviderEditor />);

    const openAiToggle = screen.getByLabelText("启用 OpenAI 协议");
    const anthropicToggle = screen.getByLabelText("启用 Anthropic 协议");
    expect(openAiToggle).not.toBeChecked();
    expect(anthropicToggle).not.toBeChecked();
    expect(openAiToggle).toBeDisabled();
    expect(anthropicToggle).toBeDisabled();
    expect(screen.getByLabelText("OpenAI API 地址（可选）")).toBeEnabled();
    expect(screen.getByLabelText("Anthropic API 地址（可选）")).toBeEnabled();
    expect(screen.getAllByText("已选择 0 个")).toHaveLength(2);

    fireEvent.change(screen.getByLabelText("API Key"), { target: { value: "sk-secret" } });
    fireEvent.change(screen.getByLabelText("OpenAI API 地址（可选）"), { target: { value: "https://api.example.com/v1" } });
    expect(openAiToggle).toBeEnabled();
    expect(anthropicToggle).toBeDisabled();
    expect(screen.getAllByText("尚未读取模型目录")).toHaveLength(2);
  });

  it("API Key 默认遮罩并支持主动查看明文", () => {
    render(<ProviderEditor />);

    const apiKey = screen.getByLabelText("API Key");
    expect(apiKey).toHaveAttribute("type", "password");
    expect(screen.getByRole("button", { name: "暂无 API Key 可查看" })).toBeDisabled();

    fireEvent.change(apiKey, { target: { value: "sk-secret" } });
    fireEvent.click(screen.getByRole("button", { name: "显示 API Key 明文" }));
    expect(apiKey).toHaveAttribute("type", "text");
    expect(screen.getByRole("button", { name: "隐藏 API Key" })).toBeEnabled();
  });

  it("余额与 API Key 尚未加载完成时禁止保存已有供应商", async () => {
    let resolveBalance: ((value: BalanceQueryConfig) => void) | undefined;
    let resolveApiKey: ((value: string) => void) | undefined;
    const onReadBalanceConfig = vi.fn(() => new Promise<BalanceQueryConfig>((resolve) => { resolveBalance = resolve; }));
    const onReadApiKey = vi.fn(() => new Promise<string>((resolve) => { resolveApiKey = resolve; }));
    const onSaved = vi.fn();
    render(<ProviderEditor onReadApiKey={onReadApiKey} onReadBalanceConfig={onReadBalanceConfig} onSaved={onSaved} provider={existingProvider} />);

    expect(screen.getByRole("button", { name: "保存修改" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "保存修改" }));
    expect(onSaved).not.toHaveBeenCalled();

    resolveApiKey?.("sk-saved");
    resolveBalance?.({
      providerId: existingProvider.id,
      queryScript: "({ request: { url: '{{baseUrl}}/credits', method: 'GET' }, extractor() { return { isValid: true, remaining: 1, unit: 'USD' }; } })",
      timeoutSeconds: 10,
      enabled: false,
      intervalMinutes: 30,
    });
    await waitFor(() => expect(screen.getByRole("button", { name: "保存修改" })).toBeEnabled());
  });

  it("只保存用户从发现目录中明确选择的接入模型", async () => {
    const discovered = [
      { protocol: "OpenAi", id: "model-a", source: "discovered" },
      { protocol: "OpenAi", id: "model-b", source: "discovered" },
      { protocol: "OpenAi", id: "model-c", source: "discovered" },
    ] as const;
    const onDiscover = vi.fn().mockResolvedValue(discovered);
    const onInspect = vi.fn().mockResolvedValue({
      models: discovered,
      discoveryError: null,
      probes: [
        { capability: "openai_responses", modelId: "model-b", status: "success", statusCode: 200, latencyMs: 8, message: "能力验证成功" },
        { capability: "openai_chat_completions", modelId: "model-b", status: "path_unsupported", statusCode: 404, latencyMs: 7, message: "路径不支持" },
      ],
    });
    const onSaved = vi.fn();
    render(<ProviderEditor onDiscover={onDiscover} onInspect={onInspect} onSaved={onSaved} />);
    fillNewProvider();

    fireEvent.click(screen.getByRole("button", { name: "配置 OpenAI 接入模型" }));
    expect(await screen.findByRole("checkbox", { name: /model-a/ })).not.toBeChecked();
    fireEvent.click(screen.getByRole("checkbox", { name: /model-b/ }));
    fireEvent.click(screen.getByRole("button", { name: "应用选择" }));

    expect(screen.getByText("已选择 1 个")).toBeVisible();
    expect(screen.getByLabelText("OpenAI 连接验证模型")).toHaveValue("");
    fireEvent.click(screen.getByLabelText("启用 OpenAI 协议"));
    await waitFor(() => expect(screen.getByLabelText("启用 OpenAI 协议")).toBeChecked());
    expect(onInspect).toHaveBeenCalledWith(expect.objectContaining({ validationModelId: "" }));

    fireEvent.click(screen.getByRole("button", { name: "保存供应商" }));
    await waitFor(() => expect(onSaved).toHaveBeenCalledWith(expect.objectContaining({
      draft: expect.objectContaining({ models: [{ protocol: "OpenAi", id: "model-b", source: "discovered" }] }),
      validationModels: [],
      capabilityProbes: [
        { capability: "openai_responses", modelId: "model-b", status: "success", statusCode: 200, latencyMs: 8, message: "能力验证成功" },
        { capability: "openai_chat_completions", modelId: "model-b", status: "path_unsupported", statusCode: 404, latencyMs: 7, message: "路径不支持" },
      ],
    })));
  });

  it("将模型目录的 HTTP 404 归类为不支持并直接提供自定义模型", async () => {
    const onDiscover = vi.fn().mockRejectedValue(new Error("HTTP 404: Not Found"));
    render(<ProviderEditor onDiscover={onDiscover} />);
    fillNewProvider();

    fireEvent.click(screen.getByRole("button", { name: "配置 OpenAI 接入模型" }));

    expect(await screen.findByText("供应商未提供模型列表")).toBeVisible();
    await waitFor(() => expect(screen.getByRole("tab", { name: "自定义模型" })).toHaveAttribute("aria-selected", "true"));
    expect(screen.queryByText("模型目录读取失败")).not.toBeInTheDocument();
  });

  it("正确显示 Rust snake_case 序列化的 OpenAI 能力名称", async () => {
    const onInspect = vi.fn().mockResolvedValue({
      models: [{ protocol: "OpenAi", id: "Model-X", source: "manual" }],
      discoveryError: null,
      probes: [
        { capability: "open_ai_responses", modelId: "Model-X", status: "upstream_failure", statusCode: 400, latencyMs: 8, message: "上游服务异常" },
        { capability: "open_ai_chat_completions", modelId: "Model-X", status: "success", statusCode: 200, latencyMs: 8, message: "能力验证成功" },
      ],
    } as unknown as ProviderEndpointInspection);
    render(<ProviderEditor onInspect={onInspect} />);
    fillNewProvider();
    await addManualModel("OpenAI", "Model-X");

    fireEvent.click(screen.getByLabelText("启用 OpenAI 协议"));

    expect(await screen.findByText("Responses API")).toBeVisible();
    expect(screen.getByText("Chat Completions API")).toBeVisible();
    expect(screen.queryByText("Messages API")).not.toBeInTheDocument();
  });

  it("点击开启时先校验，成功后才开启并保存真实模型 ID", async () => {
    let resolveInspection: ((inspection: ProviderEndpointInspection) => void) | undefined;
    const onInspect = vi.fn(() => new Promise<ProviderEndpointInspection>((resolve) => { resolveInspection = resolve; }));
    const onSaved = vi.fn();
    render(<ProviderEditor onInspect={onInspect} onSaved={onSaved} />);
    fillNewProvider();

    const toggle = screen.getByLabelText("启用 OpenAI 协议");
    expect(toggle).toBeEnabled();
    await addManualModel("OpenAI", "Model-X");
    expect(toggle).toBeEnabled();
    fireEvent.click(toggle);
    expect(toggle).not.toBeChecked();
    expect(toggle).toBeDisabled();
    expect(screen.getByText("正在校验可用性")).toBeVisible();
    expect(onInspect).toHaveBeenCalledWith({
      protocol: "OpenAi",
      baseUrl: "https://api.example.com/v1",
      fullUrl: false,
      useSystemProxy: false,
      apiKey: "sk-secret",
      providerId: null,
      validationModelId: "",
    });

    resolveInspection?.({
      models: [{ protocol: "OpenAi", id: "Model-X", source: "discovered" }],
      discoveryError: null,
      probes: [
        { capability: "openai_responses", modelId: "Model-X", status: "success", statusCode: 200, latencyMs: 8, message: "能力验证成功" },
        { capability: "openai_chat_completions", modelId: "Model-X", status: "path_unsupported", statusCode: 404, latencyMs: 7, message: "上游不支持目标 API 路径或响应格式" },
      ],
    });
    await waitFor(() => expect(toggle).toBeChecked());
    expect(screen.getByText("已选择 1 个")).toBeVisible();
    expect(screen.getByText("Responses API").closest("li")).toHaveClass("is-success");
    expect(screen.getByText("Chat Completions API").closest("li")).toHaveClass("is-path_unsupported");

    fireEvent.click(screen.getByRole("button", { name: "保存供应商" }));
    await waitFor(() => expect(onSaved).toHaveBeenCalledWith(expect.objectContaining({
      draft: {
        name: "官方 API",
        websiteUrl: "",
        baseUrl: "",
        fullUrl: false,
        useSystemProxy: false,
        endpoints: [{ protocol: "OpenAi", baseUrl: "https://api.example.com/v1", priority: 1, enabled: true }],
        models: [{ protocol: "OpenAi", id: "Model-X", source: "manual" }],
      },
      apiKey: "sk-secret",
      validationModels: [],
    })));
  });

  it("验证模型不可用时不阻断供应商接入", async () => {
    const onInspect = vi.fn().mockResolvedValue({
      models: [{ protocol: "OpenAi", id: "Model-X", source: "manual" }],
      discoveryError: "模型列表不可用",
      probes: [
        { capability: "openai_responses", modelId: "Model-X", status: "model_unavailable", statusCode: 400, latencyMs: 8, message: "验证模型不存在或当前账号无权使用" },
        { capability: "openai_chat_completions", modelId: "Model-X", status: "model_unavailable", statusCode: 400, latencyMs: 7, message: "验证模型不存在或当前账号无权使用" },
      ],
    });
    const onSaved = vi.fn();
    render(<ProviderEditor onInspect={onInspect} onSaved={onSaved} />);
    fillNewProvider();
    await addManualModel("OpenAI", "Model-X");
    fireEvent.change(screen.getByLabelText("OpenAI 连接验证模型"), { target: { value: "Model-X" } });

    const toggle = screen.getByLabelText("启用 OpenAI 协议");
    fireEvent.click(toggle);

    await waitFor(() => expect(toggle).toBeChecked());
    fireEvent.click(screen.getByRole("button", { name: "保存供应商" }));
    await waitFor(() => expect(onSaved).toHaveBeenCalledWith(expect.objectContaining({
      validationModels: [{ protocol: "OpenAi", modelId: "Model-X" }],
    })));
  });

  it("校验失败时保持关闭，但允许保存有效配置", async () => {
    const onInspect = vi.fn().mockResolvedValue({
      models: [{ protocol: "OpenAi", id: "Model-X", source: "manual" }],
      discoveryError: "模型列表不可用",
      probes: [
        { capability: "openai_responses", modelId: "Model-X", status: "authentication_failure", statusCode: 401, latencyMs: 8, message: "上游拒绝凭据或当前凭据无权限" },
        { capability: "openai_chat_completions", modelId: "Model-X", status: "authentication_failure", statusCode: 401, latencyMs: 8, message: "上游拒绝凭据或当前凭据无权限" },
      ],
    });
    const onSaved = vi.fn();
    render(<ProviderEditor onInspect={onInspect} onSaved={onSaved} />);
    fillNewProvider();
    await addManualModel("OpenAI", "Model-X");

    const toggle = screen.getByLabelText("启用 OpenAI 协议");
    fireEvent.click(toggle);
    expect(await screen.findAllByLabelText(/鉴权失败/)).toHaveLength(2);
    expect(screen.getByText("未提供模型列表，可自定义模型")).toBeVisible();
    expect(toggle).not.toBeChecked();
    expect(toggle).toBeEnabled();

    fireEvent.click(screen.getByRole("button", { name: "保存供应商" }));
    await waitFor(() => expect(onSaved).toHaveBeenCalledWith(expect.objectContaining({
      draft: {
        name: "官方 API",
        websiteUrl: "",
        baseUrl: "",
        fullUrl: false,
        useSystemProxy: false,
        endpoints: [{ protocol: "OpenAi", baseUrl: "https://api.example.com/v1", priority: 1, enabled: false }],
        models: [{ protocol: "OpenAi", id: "Model-X", source: "manual" }],
      },
      apiKey: "sk-secret",
      validationModels: [],
    })));
  });

  it("编辑时自动回填官网和已保存密钥，修改优先级不关闭协议", async () => {
    const onInspect = vi.fn().mockResolvedValue({
      models: [{ protocol: "OpenAi", id: "gpt-5-mini", source: "discovered" }],
      discoveryError: null,
      probes: [
        { capability: "openai_responses", modelId: "gpt-5-mini", status: "success", statusCode: 200, latencyMs: 8, message: "能力验证成功" },
        { capability: "openai_chat_completions", modelId: "gpt-5-mini", status: "success", statusCode: 200, latencyMs: 8, message: "能力验证成功" },
      ],
    });
    const onReadApiKey = vi.fn().mockResolvedValue("sk-saved-secret");
    render(<ProviderEditor onInspect={onInspect} onReadApiKey={onReadApiKey} provider={existingProvider} />);

    const toggle = screen.getByLabelText("启用 OpenAI 协议");
    expect(toggle).toBeChecked();
    expect(screen.getByText("已选择 2 个")).toBeVisible();
    expect(screen.getByLabelText("OpenAI 连接验证模型")).toHaveValue("gpt-5-mini");
    expect(screen.getByLabelText("官网地址")).toHaveValue("https://input.im");
    await waitFor(() => expect(screen.getByLabelText("API Key")).toHaveValue("sk-saved-secret"));
    expect(onReadApiKey).toHaveBeenCalledWith("provider-input");

    fireEvent.change(screen.getByLabelText("OpenAI 优先级"), { target: { value: "2" } });
    expect(toggle).toBeChecked();
    expect(screen.getByText("已选择 2 个")).toBeVisible();
    expect(onInspect).not.toHaveBeenCalled();
  });

  it("旧供应商未完成补充验证也可以直接保存当前启用状态", async () => {
    const onSaved = vi.fn();
    render(<ProviderEditor
      onReadApiKey={vi.fn().mockResolvedValue("sk-saved-secret")}
      onSaved={onSaved}
      provider={{
        ...existingProvider,
        missingCapabilities: ["openai_chat_completions"],
      }}
    />);

    const toggle = screen.getByLabelText("启用 OpenAI 协议");
    await waitFor(() => expect(screen.getByLabelText("API Key")).toHaveValue("sk-saved-secret"));
    expect(toggle).toBeChecked();
    fireEvent.click(screen.getByRole("button", { name: "保存修改" }));
    await waitFor(() => expect(onSaved).toHaveBeenCalledWith(expect.objectContaining({
      draft: expect.objectContaining({
        endpoints: [expect.objectContaining({ protocol: "OpenAi", enabled: true })],
      }),
    })));
  });

  it("保存修改时主按钮显示 loading 并禁用系统代理", async () => {
    let resolveSaved: (() => void) | undefined;
    const onSaved = vi.fn(() => new Promise<void>((resolve) => { resolveSaved = resolve; }));
    render(<ProviderEditor
      onReadApiKey={vi.fn().mockResolvedValue("sk-saved-secret")}
      onSaved={onSaved}
      provider={existingProvider}
    />);

    await waitFor(() => expect(screen.getByLabelText("API Key")).toHaveValue("sk-saved-secret"));
    fireEvent.click(screen.getByRole("button", { name: "保存修改" }));

    const savingButton = await screen.findByRole("button", { name: "保存中" });
    expect(savingButton).toBeDisabled();
    expect(savingButton).toHaveAttribute("aria-busy", "true");
    expect(savingButton.querySelector(".is-spinning")).toBeInTheDocument();
    expect(screen.getByLabelText("使用系统代理")).toBeDisabled();
    expect(screen.queryByText("正在保存供应商")).not.toBeInTheDocument();

    resolveSaved?.();
    await waitFor(() => expect(screen.getByRole("button", { name: "保存修改" })).toBeEnabled());
  });
});
