import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { vi } from "vitest";
import { commands } from "../../lib/commands";
import type {
  BackupManifest,
  ClientModelCandidate,
  ClientView,
  RoutingPolicyView,
  TakeoverPlan,
} from "../../lib/contracts";
import { ClientAccessPage } from "./ClientAccessPage";

const client: ClientView = {
  id: "codex",
  name: "Codex",
  installed: true,
  managed: true,
  partial: false,
  path: "~/.codex/config.toml",
  protocol: "OpenAI 协议",
  error: undefined,
  publishedModelCount: 1,
  mappingModelCount: 0,
  unavailableModelCount: 0,
  configUpdatedAt: 1_786_864_000,
};

const candidates: ClientModelCandidate[] = [
  {
    exactModelId: "gpt-5.6-sol",
    sourceProviderCount: 2,
    sourceProviderNames: ["INPUT", "阿里百炼"],
    availableProviderCount: 2,
    availableProviderNames: ["INPUT", "阿里百炼"],
    selected: true,
    state: "ready",
    message: null,
  },
  {
    exactModelId: "qwen-3.8",
    sourceProviderCount: 2,
    sourceProviderNames: ["AIHUB", "INPUT"],
    availableProviderCount: 0,
    availableProviderNames: [],
    selected: false,
    state: "pending_verification",
    message: "等待具体模型验证",
  },
];

const fiveSelectedCandidates: ClientModelCandidate[] = Array.from({ length: 5 }, (_, index) => ({
  exactModelId: `model-${index + 1}`,
  sourceProviderCount: 1,
  sourceProviderNames: ["INPUT"],
  availableProviderCount: 1,
  availableProviderNames: ["INPUT"],
  selected: true,
  state: "ready",
  message: null,
}));

const takeoverPlan: TakeoverPlan = {
  clientId: "opencode",
  path: "~/.config/opencode/opencode.json",
  originalChecksum: "checksum-before-takeover",
  updatedContents: [123, 125],
};

const backupManifest: BackupManifest = {
  originalPath: "~/.config/opencode/opencode.json",
  backupPath: "~/.config/opencode/opencode.json.localgate.bak",
  checksum: "checksum-before-takeover",
};

const routingPolicy: RoutingPolicyView = {
  protocol: "OpenAi",
  ownerEnabled: false,
  providers: [],
  model: null,
  priorityWarning: null,
};

beforeEach(() => {
  const host = document.createElement("div");
  host.id = "app-overlay-host";
  document.body.append(host);
  vi.spyOn(commands, "listClients").mockResolvedValue([client]);
  vi.spyOn(commands, "listClientModelCandidates").mockResolvedValue(candidates);
  vi.spyOn(commands, "getRoutingPolicy").mockResolvedValue(routingPolicy);
  vi.spyOn(commands, "setRoutingProviderOrder").mockResolvedValue(routingPolicy);
});

afterEach(() => {
  document.getElementById("app-overlay-host")?.remove();
  vi.restoreAllMocks();
});

describe("client access page", () => {
  it("优先选择已接管客户端并只读加载其已发布模型", async () => {
    const save = vi.spyOn(commands, "saveClientModelPublications");
    const preview = vi.spyOn(commands, "previewClientTakeover");
    vi.spyOn(commands, "listClients").mockResolvedValue([
      { ...client, id: "codex", name: "Codex", managed: false },
      {
        ...client,
        id: "opencode",
        name: "OpenCode",
        managed: true,
        path: "~/.config/opencode/opencode.json",
      },
    ]);
    const listCandidates = vi.spyOn(commands, "listClientModelCandidates").mockResolvedValue(candidates);

    render(<ClientAccessPage />);

    expect(await screen.findByRole("heading", { name: "OpenCode" })).toBeVisible();
    await waitFor(() => expect(listCandidates).toHaveBeenCalledWith("opencode"));
    expect(save).not.toHaveBeenCalled();
    expect(preview).not.toHaveBeenCalled();
  });

  it("切换客户端读取对应候选并保持单一选中态", async () => {
    vi.spyOn(commands, "listClients").mockResolvedValue([
      client,
      { ...client, id: "opencode", name: "OpenCode", managed: false },
    ]);
    const listCandidates = vi.spyOn(commands, "listClientModelCandidates").mockResolvedValue(candidates);
    render(<ClientAccessPage />);

    fireEvent.click(await screen.findByRole("button", { name: "选择 OpenCode" }));

    await waitFor(() => expect(listCandidates).toHaveBeenLastCalledWith("opencode"));
    expect(screen.getByRole("button", { name: "选择 OpenCode" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "选择 Codex" })).toHaveAttribute("aria-pressed", "false");
  });

  it("默认显示四个模型并在固定视口中展开和收起", async () => {
    vi.spyOn(commands, "listClientModelCandidates").mockResolvedValue(fiveSelectedCandidates);
    render(<ClientAccessPage />);

    const focusCard = await screen.findByRole("region", { name: "客户端接入焦点台" });
    expect(await within(focusCard).findByText("model-4")).toBeVisible();
    expect(within(focusCard).queryByText("model-5")).not.toBeInTheDocument();
    const expand = screen.getByRole("button", { name: /另有 1 个模型/ });
    fireEvent.click(expand);
    expect(within(focusCard).getByText("model-5")).toBeVisible();
    expect(expand).toHaveAttribute("aria-expanded", "true");
    fireEvent.click(screen.getByRole("button", { name: /收起模型/ }));
    expect(within(focusCard).queryByText("model-5")).not.toBeInTheDocument();
  });

  it("使用真实 Logo、连续列表和统一配置模型按钮", async () => {
    render(<ClientAccessPage />);

    expect(await screen.findByRole("img", { name: "Codex" })).toBeVisible();
    const focusCard = await screen.findByRole("region", { name: "客户端接入焦点台" });
    expect(await within(focusCard).findByText("gpt-5.6-sol")).toBeVisible();
    expect(screen.getByRole("button", { name: "配置 Codex 模型" })).toBeVisible();
  });

  it("搜索只过滤可见行且部分失败后保留草稿", async () => {
    vi.spyOn(commands, "saveClientModelPublications").mockResolvedValue({
      clientId: "codex",
      publishedModelIds: ["gpt-5.6-sol"],
      failedModelIds: ["qwen-3.8"],
      configUpdatedAt: null,
    });
    render(<ClientAccessPage />);
    fireEvent.click(await screen.findByRole("button", { name: "配置 Codex 模型" }));
    const dialog = await screen.findByRole("dialog", { name: "Codex 的模型" });
    const qwenCheckbox = await within(dialog).findByRole("checkbox", { name: /qwen-3.8/ });
    fireEvent.click(qwenCheckbox);
    fireEvent.change(within(dialog).getByRole("searchbox", { name: "搜索模型" }), {
      target: { value: "gpt" },
    });

    expect(within(dialog).queryByText("qwen-3.8")).not.toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole("button", { name: "保存并更新" }));

    expect(await within(dialog).findByText(/qwen-3.8/)).toBeVisible();
    expect(within(dialog).getByRole("checkbox", { name: /qwen-3.8/ })).toBeChecked();
    expect(within(dialog).getByRole("checkbox", { name: /gpt-5.6-sol/ })).toBeChecked();
  });

  it("分别展示发现来源、可用来源和无来源原因", async () => {
    render(<ClientAccessPage />);
    fireEvent.click(await screen.findByRole("button", { name: "配置 Codex 模型" }));
    const dialog = await screen.findByRole("dialog", { name: "Codex 的模型" });

    expect(await within(dialog).findByText("发现于：AIHUB、INPUT")).toBeVisible();
    expect(within(dialog).getByText("保存时验证")).toBeVisible();
    expect(within(dialog).getByText("可用来源：INPUT、阿里百炼")).toBeVisible();
    expect(within(dialog).getByText("2 个可用供应商")).toBeVisible();
    expect(within(dialog).queryByText("暂无可用来源")).not.toBeInTheDocument();
  });

  it("打开抽屉只读取候选，不验证或保存模型", async () => {
    const listCandidates = vi.spyOn(commands, "listClientModelCandidates");
    const save = vi.spyOn(commands, "saveClientModelPublications");
    const preview = vi.spyOn(commands, "previewClientTakeover");
    const apply = vi.spyOn(commands, "applyClientTakeover");
    render(<ClientAccessPage />);

    fireEvent.click(await screen.findByRole("button", { name: "配置 Codex 模型" }));
    const dialog = await screen.findByRole("dialog", { name: "Codex 的模型" });
    await within(dialog).findByText("gpt-5.6-sol");

    expect(listCandidates).toHaveBeenCalledTimes(2);
    expect(listCandidates).toHaveBeenNthCalledWith(1, "codex");
    expect(listCandidates).toHaveBeenNthCalledWith(2, "codex");
    expect(save).not.toHaveBeenCalled();
    expect(preview).not.toHaveBeenCalled();
    expect(apply).not.toHaveBeenCalled();
  });

  it("候选加载完成后聚焦搜索框", async () => {
    render(<ClientAccessPage />);
    fireEvent.click(await screen.findByRole("button", { name: "配置 Codex 模型" }));

    const search = await screen.findByRole("searchbox", { name: "搜索模型" });
    await waitFor(() => expect(search).toHaveFocus());
  });

  it("候选加载失败时显示原因并允许重新加载", async () => {
    const loadCandidates = vi
      .spyOn(commands, "listClientModelCandidates")
      .mockResolvedValueOnce(candidates)
      .mockRejectedValueOnce(new Error("无法读取候选模型"))
      .mockResolvedValueOnce(candidates);
    render(<ClientAccessPage />);
    fireEvent.click(await screen.findByRole("button", { name: "配置 Codex 模型" }));
    const dialog = await screen.findByRole("dialog", { name: "Codex 的模型" });

    expect(await within(dialog).findByRole("alert")).toHaveTextContent("无法读取候选模型");
    expect(within(dialog).queryByText("无匹配项")).not.toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole("button", { name: "重新加载候选模型" }));

    expect(await within(dialog).findByText("gpt-5.6-sol")).toBeVisible();
    expect(loadCandidates).toHaveBeenCalledTimes(3);
  });

  it("区分没有候选、无搜索结果和不可用模型", async () => {
    const unavailableCandidates: ClientModelCandidate[] = [
      ...candidates,
      {
        exactModelId: "glm-5.2",
        sourceProviderCount: 0,
        sourceProviderNames: [],
        availableProviderCount: 0,
        availableProviderNames: [],
        selected: false,
        state: "unavailable",
        message: "所有来源均验证失败",
      },
    ];
    vi.spyOn(commands, "listClientModelCandidates")
      .mockResolvedValueOnce(candidates)
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce(candidates)
      .mockResolvedValueOnce(unavailableCandidates);
    const { unmount } = render(<ClientAccessPage />);
    fireEvent.click(await screen.findByRole("button", { name: "配置 Codex 模型" }));
    expect(await screen.findByText("没有可配置模型")).toBeVisible();
    unmount();

    render(<ClientAccessPage />);
    fireEvent.click(await screen.findByRole("button", { name: "配置 Codex 模型" }));
    const dialog = await screen.findByRole("dialog", { name: "Codex 的模型" });
    const unavailable = await within(dialog).findByRole("checkbox", { name: /glm-5.2/ });
    expect(unavailable).not.toBeDisabled();
    expect(within(dialog).getByText("所有来源均验证失败")).toBeVisible();
    fireEvent.change(within(dialog).getByRole("searchbox", { name: "搜索模型" }), {
      target: { value: "not-found" },
    });
    expect(within(dialog).getByText("无匹配项")).toBeVisible();
  });

  it("脏草稿使用应用内确认弹窗关闭，继续编辑不会修改配置", async () => {
    const save = vi.spyOn(commands, "saveClientModelPublications");
    render(<ClientAccessPage />);
    fireEvent.click(await screen.findByRole("button", { name: "配置 Codex 模型" }));
    const dialog = await screen.findByRole("dialog", { name: "Codex 的模型" });
    fireEvent.click(within(dialog).getByRole("checkbox", { name: /qwen-3.8/ }));

    fireEvent.click(within(dialog).getByRole("button", { name: "关闭" }));
    let confirmation = await screen.findByRole("dialog", { name: "放弃未保存的模型选择？" });
    fireEvent.click(within(confirmation).getByRole("button", { name: "继续编辑" }));
    expect(dialog).toBeVisible();

    fireEvent.keyDown(dialog, { key: "Escape" });
    confirmation = await screen.findByRole("dialog", { name: "放弃未保存的模型选择？" });
    fireEvent.click(within(confirmation).getByRole("button", { name: "放弃更改" }));

    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(save).not.toHaveBeenCalled();
  });

  it("保存成功后关闭抽屉并把焦点返回触发按钮", async () => {
    vi.spyOn(commands, "saveClientModelPublications").mockResolvedValue({
      clientId: "codex",
      publishedModelIds: ["gpt-5.6-sol"],
      failedModelIds: [],
      configUpdatedAt: 1_786_864_001,
    });
    render(<ClientAccessPage />);
    const trigger = await screen.findByRole("button", { name: "配置 Codex 模型" });
    fireEvent.click(trigger);
    const dialog = await screen.findByRole("dialog", { name: "Codex 的模型" });
    fireEvent.click(within(dialog).getByRole("button", { name: "保存并更新" }));

    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(trigger).toHaveFocus();
  });

  it("未接管客户端保存可用模型后执行真实接管流程", async () => {
    const unmanaged: ClientView = {
      ...client,
      id: "opencode",
      name: "OpenCode",
      managed: false,
      path: "~/.config/opencode/opencode.json",
    };
    vi.spyOn(commands, "listClients").mockResolvedValue([unmanaged]);
    vi.spyOn(commands, "saveClientModelPublications").mockResolvedValue({
      clientId: "opencode",
      publishedModelIds: ["gpt-5.6-sol"],
      failedModelIds: [],
      configUpdatedAt: 1_786_864_001,
    });
    const preview = vi.spyOn(commands, "previewClientTakeover").mockResolvedValue(takeoverPlan);
    const apply = vi.spyOn(commands, "applyClientTakeover").mockResolvedValue(backupManifest);
    render(<ClientAccessPage />);

    fireEvent.click(await screen.findByRole("button", { name: "接管 OpenCode" }));
    const dialog = await screen.findByRole("dialog", { name: "OpenCode 的模型" });
    fireEvent.click(await within(dialog).findByRole("button", { name: "保存并更新" }));

    await waitFor(() => expect(preview).toHaveBeenCalledWith("opencode"));
    expect(apply).toHaveBeenCalledWith(takeoverPlan);
  });

  it("未安装客户端只保存模型而不接管", async () => {
    vi.spyOn(commands, "listClients").mockResolvedValue([{ ...client, installed: false, managed: false }]);
    vi.spyOn(commands, "saveClientModelPublications").mockResolvedValue({
      clientId: "codex",
      publishedModelIds: ["gpt-5.6-sol"],
      failedModelIds: [],
      configUpdatedAt: 1_786_864_001,
    });
    const preview = vi.spyOn(commands, "previewClientTakeover");
    render(<ClientAccessPage />);

    fireEvent.click(await screen.findByRole("button", { name: "配置 Codex 模型" }));
    const dialog = await screen.findByRole("dialog", { name: "Codex 的模型" });
    fireEvent.click(await within(dialog).findByRole("button", { name: "保存并更新" }));

    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(preview).not.toHaveBeenCalled();
  });

  it("恢复入口只对已接管客户端显示并在失败时保持状态", async () => {
    vi.spyOn(commands, "restoreClient").mockRejectedValue(new Error("恢复失败"));
    render(<ClientAccessPage />);

    fireEvent.click(await screen.findByRole("button", { name: "恢复 Codex 原配置" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("恢复失败");
    expect(screen.getByText("已接管", { selector: ".client-state-badge" })).toBeVisible();
  });
});
