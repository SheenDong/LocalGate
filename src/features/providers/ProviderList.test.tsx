import { useState } from "react";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { BalanceState, ProviderSummary } from "../../lib/contracts";
import type { BalanceCatalog } from "../balance/useBalanceCatalog";
import { commands } from "../../lib/commands";
import type { ProviderCatalog } from "./useProviderCatalog";
import { ProviderList } from "./ProviderList";

vi.mock("../../lib/commands", () => ({
  commands: {
    discoverProviderModels: vi.fn(),
    inspectProviderEndpoint: vi.fn(),
    createProvider: vi.fn(),
    updateProvider: vi.fn(),
    deleteProvider: vi.fn(),
    readProviderApiKey: vi.fn().mockResolvedValue("sk-saved-secret"),
    readProviderLogo: vi.fn(),
  },
}));

const providers: ProviderSummary[] = [
  {
    id: "provider-anyrouter",
    name: "AnyRouter",
    enabled: true,
    hasApiKey: true,
    protocols: ["OpenAi", "Anthropic"],
    health: "Unknown",
    models: [],
    validationModels: [],
    endpoints: [
      { protocol: "OpenAi", baseUrl: "https://api.example.com", priority: 1, enabled: true },
      { protocol: "Anthropic", baseUrl: "https://api.example.com", priority: 2, enabled: false },
    ],
    websiteUrl: "https://anyrouter.example",
    baseUrl: "",
    fullUrl: false,
    useSystemProxy: false,
    logoState: "Missing",
    logoVersion: null,
    capabilityValidations: [],
    missingCapabilities: [],
  },
  {
    id: "provider-siliconflow",
    name: "SiliconFlow",
    enabled: false,
    hasApiKey: true,
    protocols: ["OpenAi"],
    health: "Disabled",
    models: [],
    validationModels: [],
    endpoints: [{ protocol: "OpenAi", baseUrl: "https://api.siliconflow.cn", priority: 1, enabled: false }],
    websiteUrl: "",
    baseUrl: "",
    fullUrl: false,
    useSystemProxy: false,
    logoState: "Missing",
    logoVersion: null,
    capabilityValidations: [],
    missingCapabilities: [],
  },
];

function catalog(): ProviderCatalog {
  return {
    providers,
    setProviders: vi.fn(),
    loading: false,
    error: "",
    reload: vi.fn(),
  };
}

function StatefulProviderList() {
  const [currentProviders, setCurrentProviders] = useState(providers);
  return (
    <ProviderList catalog={{
      ...catalog(),
      providers: currentProviders,
      setProviders: setCurrentProviders,
    }} />
  );
}

describe("供应商列表", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(commands.deleteProvider).mockResolvedValue();
    const host = document.createElement("div");
    host.id = "app-overlay-host";
    document.body.append(host);
  });

  afterEach(() => {
    vi.useRealTimers();
    document.getElementById("app-overlay-host")?.remove();
  });

  it("供应商对象列表只显示已启用协议及当前状态和余额", () => {
    const { container } = render(<ProviderList catalog={catalog()} />);

    expect(screen.getByRole("region", { name: "供应商列表" })).toHaveClass("provider-stage");
    expect(screen.getByText("AnyRouter")).toBeVisible();
    expect(screen.getByText("01 / ONLINE")).toBeVisible();
    expect(screen.getAllByText("OpenAI")).toHaveLength(1);
    expect(screen.queryByText("Anthropic")).not.toBeInTheDocument();
    expect(screen.getAllByText("O")[0]).toHaveClass("provider-protocol-mark--openai");
    expect(screen.queryByText("A")).not.toBeInTheDocument();
    expect(screen.getAllByText("--")[0]).toBeVisible();
    expect(container.querySelector(".provider-avatar")).not.toBeInTheDocument();
    expect(container.querySelector(".provider-row")).not.toBeInTheDocument();
  });

  it("混合协议标签始终按 OpenAI 和 Anthropic 顺序展示", () => {
    const mixed = {
      ...providers[0],
      id: "provider-mixed",
      name: "Atlas",
      endpoints: [
        { protocol: "Anthropic" as const, baseUrl: "https://api.example.com", priority: 1, enabled: true },
        { protocol: "OpenAi" as const, baseUrl: "https://api.example.com", priority: 2, enabled: true },
      ],
    };
    render(<ProviderList catalog={{ ...catalog(), providers: [mixed] }} />);

    const labels = screen.getAllByText(/^(OpenAI|Anthropic)$/);
    expect(labels.map((item) => item.textContent?.replace(/^(O|A)/, ""))).toEqual(["OpenAI", "Anthropic"]);
  });

  it("将搜索与添加供应商放在同一个页头动作区", () => {
    const { container } = render(<ProviderList catalog={catalog()} />);
    const actions = container.querySelector(".page-header__actions");
    const search = screen.getByRole("button", { name: "搜索供应商" });
    const add = screen.getByRole("button", { name: "添加供应商" });

    expect(actions).toContainElement(search);
    expect(actions).toContainElement(add);
    expect(search.compareDocumentPosition(add) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(container.querySelector(".provider-list-tools")).not.toBeInTheDocument();
  });

  it("余额失败立即显示占位并允许单独刷新", () => {
    const failed: BalanceState = { providerId: providers[0].id, version: 2, status: "failed", amount: null, unit: null, queriedAt: 100, error: "上游返回 401" };
    const query = vi.fn();
    const balances: BalanceCatalog = { states: { [providers[0].id]: failed }, loading: false, error: "", query };
    render(<ProviderList balances={balances} catalog={{ ...catalog(), providers: [providers[0]] }} />);

    expect(screen.getByText("查询失败")).toBeVisible();
    expect(screen.getByText("--")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "刷新 AnyRouter 余额" }));
    expect(query).toHaveBeenCalledWith(providers[0].id);
  });

  it("余额最多显示两位小数且不补零", () => {
    const success: BalanceState = { providerId: providers[0].id, version: 2, status: "success", amount: "318.96267484", unit: "USD", queriedAt: Date.now() - 5 * 60_000, error: null };
    const balances: BalanceCatalog = { states: { [providers[0].id]: success }, loading: false, error: "", query: vi.fn() };
    render(<ProviderList balances={balances} catalog={{ ...catalog(), providers: [providers[0]] }} />);

    expect(screen.getByText("USD 318.96")).toBeVisible();
  });

  it("显示余额上次更新时间并每分钟推进", () => {
    vi.useFakeTimers();
    const now = new Date("2026-08-18T12:00:00+08:00").getTime();
    vi.setSystemTime(now);
    const success: BalanceState = { providerId: providers[0].id, version: 2, status: "success", amount: "318.96", unit: "USD", queriedAt: now - 30_000, error: null };
    const balances: BalanceCatalog = { states: { [providers[0].id]: success }, loading: false, error: "", query: vi.fn() };
    render(<ProviderList balances={balances} catalog={{ ...catalog(), providers: [providers[0]] }} />);

    expect(screen.getByText("刚刚")).toHaveAttribute("title", expect.stringMatching(/^上次更新：/));
    act(() => vi.advanceTimersByTime(60_000));
    expect(screen.getByText("1 分钟前")).toHaveAttribute("title", expect.stringMatching(/^上次更新：/));
    expect(screen.queryByText("已更新")).not.toBeInTheDocument();
  });

  it("余额查询关闭时不允许刷新", () => {
    const disabled: BalanceState = { providerId: providers[0].id, version: 2, status: "disabled", amount: null, unit: null, queriedAt: null, error: null };
    const query = vi.fn();
    const balances: BalanceCatalog = { states: { [providers[0].id]: disabled }, loading: false, error: "", query };
    render(<ProviderList balances={balances} catalog={{ ...catalog(), providers: [providers[0]] }} />);

    expect(screen.getByRole("button", { name: "刷新 AnyRouter 余额" })).toBeDisabled();
    expect(query).not.toHaveBeenCalled();
  });

  it("展开搜索后实时过滤供应商", () => {
    render(<ProviderList catalog={catalog()} />);
    fireEvent.click(screen.getByRole("button", { name: "搜索供应商" }));
    fireEvent.change(screen.getByLabelText("搜索供应商"), { target: { value: "silicon" } });

    expect(screen.getByText("SiliconFlow")).toBeVisible();
    expect(screen.queryByText("AnyRouter")).not.toBeInTheDocument();
  });

  it("通过更多菜单进入统一编辑界面", () => {
    render(<ProviderList catalog={catalog()} />);
    fireEvent.click(screen.getByRole("button", { name: "更多 AnyRouter" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "编辑 AnyRouter" }));

    expect(screen.getByRole("heading", { name: "编辑供应商" })).toBeVisible();
    expect(screen.getByLabelText("供应商名称")).toHaveValue("AnyRouter");
  });

  it("标记旧供应商并从更多菜单进入补充验证", () => {
    const legacy = {
      ...providers[0],
      name: "INPUT",
      models: [{ protocol: "OpenAi" as const, id: "gpt-5.6-sol", source: "discovered" as const }],
      capabilityValidations: [{
        capability: "openai_responses" as const,
        status: "success" as const,
        verifiedAt: 1,
      }],
      missingCapabilities: ["openai_chat_completions" as const],
    };

    render(<ProviderList catalog={{ ...catalog(), providers: [legacy] }} />);

    expect(screen.getByText("需要补充验证")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "更多 INPUT" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "补充验证 INPUT" }));
    expect(screen.getByRole("heading", { name: "编辑供应商" })).toBeVisible();
    expect(screen.getByText("未验证")).toBeVisible();
  });

  it("打开补充验证编辑器不会自动请求上游", async () => {
    vi.mocked(commands.inspectProviderEndpoint).mockResolvedValueOnce({
      models: [{ protocol: "OpenAi", id: "gpt-5.6-sol", source: "discovered" }],
      discoveryError: null,
      probes: [
        { capability: "openai_responses", modelId: "gpt-5.6-sol", status: "success", statusCode: 200, latencyMs: 8, message: "能力验证成功" },
        { capability: "openai_chat_completions", modelId: "gpt-5.6-sol", status: "success", statusCode: 200, latencyMs: 9, message: "能力验证成功" },
      ],
    });
    const legacy = {
      ...providers[0],
      name: "INPUT",
      models: [{ protocol: "OpenAi" as const, id: "gpt-5.6-sol", source: "discovered" as const }],
      capabilityValidations: [],
      missingCapabilities: ["openai_responses" as const, "openai_chat_completions" as const],
    };

    render(<ProviderList catalog={{ ...catalog(), providers: [legacy] }} />);
    fireEvent.click(screen.getByRole("button", { name: "更多 INPUT" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "补充验证 INPUT" }));

    expect(commands.inspectProviderEndpoint).not.toHaveBeenCalled();
    expect(commands.updateProvider).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "补充验证" }));
    await waitFor(() => expect(commands.inspectProviderEndpoint).toHaveBeenCalledTimes(1));
    expect(commands.updateProvider).not.toHaveBeenCalled();
  });

  it("最终确认前保留供应商，确认后删除对应供应商", async () => {
    render(<StatefulProviderList />);

    fireEvent.click(screen.getByRole("button", { name: "更多 AnyRouter" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "删除 AnyRouter" }));

    const dialog = screen.getByRole("dialog", { name: "删除供应商" });
    expect(screen.getByText("AnyRouter")).toBeVisible();
    expect(commands.deleteProvider).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "确认删除" }));

    await waitFor(() => expect(screen.queryByText("AnyRouter")).not.toBeInTheDocument());
    expect(commands.deleteProvider).toHaveBeenCalledWith("provider-anyrouter");
    expect(dialog).not.toBeInTheDocument();
  });

  it("删除失败时保留供应商和确认弹窗", async () => {
    vi.mocked(commands.deleteProvider).mockRejectedValueOnce(new Error("客户端配置写入失败"));
    render(<StatefulProviderList />);

    fireEvent.click(screen.getByRole("button", { name: "更多 AnyRouter" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "删除 AnyRouter" }));
    fireEvent.click(screen.getByRole("button", { name: "确认删除" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("客户端配置写入失败");
    expect(screen.getByText("AnyRouter")).toBeVisible();
    expect(screen.getByRole("dialog", { name: "删除供应商" })).toBeVisible();
  });
});
