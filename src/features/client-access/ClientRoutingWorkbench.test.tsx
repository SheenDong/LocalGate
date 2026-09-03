import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { vi } from "vitest";
import { commands } from "../../lib/commands";
import type { ClientModelCandidate, ClientView, RoutingPolicyView } from "../../lib/contracts";
import { ClientRoutingWorkbench } from "./ClientRoutingWorkbench";

const client: ClientView = {
  id: "codex", name: "Codex", installed: true, managed: true, partial: false,
  path: "~/.codex/config.toml", protocol: "OpenAI 协议", publishedModelCount: 1, mappingModelCount: 0,
  unavailableModelCount: 0, configUpdatedAt: null,
};

const models: ClientModelCandidate[] = [{
  exactModelId: "model-a", sourceProviderCount: 3, sourceProviderNames: ["供应商 A", "供应商 B", "供应商 C"],
  availableProviderCount: 2, availableProviderNames: ["供应商 A", "供应商 B"], selected: true,
  state: "ready", message: null,
}];

function policy(ownerEnabled = false, order: string[] = ["a", "b", "c"]): RoutingPolicyView {
  const rank = new Map(order.map((id, index) => [id, index]));
  const providers = [
    { providerId: "a", providerName: "供应商 A", logoState: "Missing" as const, logoVersion: null, priority: 10, capabilities: ["openai_responses" as const] },
    { providerId: "b", providerName: "供应商 B", logoState: "Missing" as const, logoVersion: null, priority: 20, capabilities: ["openai_responses" as const] },
    { providerId: "c", providerName: "供应商 C", logoState: "Missing" as const, logoVersion: null, priority: 30, capabilities: [] as RoutingPolicyView["providers"][number]["capabilities"] },
  ].sort((left, right) => (rank.get(left.providerId) ?? 99) - (rank.get(right.providerId) ?? 99));
  return {
    protocol: "OpenAi",
    ownerEnabled,
    providers,
    model: {
      exactModelId: "model-a",
      chains: [{
        capability: "openai_responses",
        providerIds: order.filter((id) => id !== "c"),
        providerNames: order.filter((id) => id !== "c").map((id) => (id === "a" ? "供应商 A" : "供应商 B")),
        excluded: [{ providerId: "c", providerName: "供应商 C", reason: "Responses API 未验证" }],
      }],
    },
    priorityWarning: null,
  };
}

beforeEach(() => {
  vi.spyOn(commands, "getRoutingPolicy").mockResolvedValue(policy());
  vi.spyOn(commands, "setRoutingProviderOrder").mockImplementation(
    async (_protocol, providerIds, ownerEnabled) => policy(ownerEnabled, providerIds),
  );
});

afterEach(() => vi.restoreAllMocks());

function renderWorkbench() {
  return render(
    <ClientRoutingWorkbench
      client={client}
      models={models}
      onSelectedModelChange={vi.fn()}
      refreshVersion={0}
      selectedModelId="model-a"
    />,
  );
}

describe("client routing workbench", () => {
  it("展示当前模型、Owner 策略行和按位次排序的供应商列表", async () => {
    renderWorkbench();

    const workbench = await screen.findByRole("region", { name: "模型调用优先级" });
    expect(workbench).toHaveAttribute("data-protocol", "openai");
    expect(screen.getByText("先调整供应商顺序。打开 Owner 后，第 1 位供应商在可用时始终优先。")).toBeVisible();
    expect(screen.getByRole("combobox", { name: "当前模型" })).toHaveValue("model-a");
    expect(commands.getRoutingPolicy).toHaveBeenCalledWith("OpenAi", "model-a");

    const rows = await screen.findAllByRole("listitem");
    expect(rows).toHaveLength(3);
    expect(rows[0]).toHaveTextContent("供应商 A");
    expect(rows[0]).toHaveTextContent("第 1 位 · 可用");
    expect(rows[1]).toHaveTextContent("第 2 位 · 备用 · 可用");
    expect(rows[2]).toHaveTextContent("第 3 位 · 备用 · 待验证");
    expect(screen.getByRole("switch", { name: "Owner 策略" })).not.toBeChecked();
  });

  it("拖拽时显示落点横线，松开后按落点保存", async () => {
    renderWorkbench();
    const rows = await screen.findAllByRole("listitem");
    const handle = within(rows[1]).getByRole("button", { name: /供应商 B/ });
    Object.defineProperty(rows[0], "getBoundingClientRect", {
      value: () => ({ top: 0, bottom: 20, height: 20 }),
    });
    Object.defineProperty(rows[1], "getBoundingClientRect", {
      value: () => ({ top: 24, bottom: 44, height: 20 }),
    });
    Object.defineProperty(rows[2], "getBoundingClientRect", {
      value: () => ({ top: 48, bottom: 68, height: 20 }),
    });
    handle.setPointerCapture = vi.fn();

    fireEvent.pointerDown(handle, { button: 0, clientY: 34 });
    expect(rows[1]).toHaveClass("is-dragging");

    fireEvent.pointerMove(handle, { clientY: 52 });
    expect(rows[2]).toHaveClass("is-drop-after");
    expect(commands.setRoutingProviderOrder).not.toHaveBeenCalled();

    fireEvent.pointerUp(handle);

    await waitFor(() =>
      expect(commands.setRoutingProviderOrder).toHaveBeenCalledWith(
        "OpenAi", ["a", "c", "b"], false, "model-a",
      ),
    );
  });

  it("打开 Owner 后立即保存并将第 1 位标记为 Owner", async () => {
    renderWorkbench();
    await screen.findAllByRole("listitem");

    fireEvent.click(screen.getByRole("switch", { name: "Owner 策略" }));

    await waitFor(() =>
      expect(commands.setRoutingProviderOrder).toHaveBeenCalledWith(
        "OpenAi", ["a", "b", "c"], true, "model-a",
      ),
    );
    expect(await screen.findByText("服务可用时始终使用 供应商 A")).toBeVisible();
    const rows = screen.getAllByRole("listitem");
    expect(rows[0]).toHaveTextContent("Owner · 可用");
  });

  it("不展示旧的编辑流程和实时生效提示", async () => {
    renderWorkbench();
    await screen.findAllByRole("listitem");

    expect(screen.queryByRole("button", { name: "调整顺序" })).not.toBeInTheDocument();
    expect(screen.queryByText(/保存顺序|取消|实时生效/)).not.toBeInTheDocument();
    expect(screen.queryByRole("tab", { name: "OpenAI" })).not.toBeInTheDocument();
  });

  it("加载失败时展示错误并可重新加载", async () => {
    const load = vi.spyOn(commands, "getRoutingPolicy");
    load.mockRejectedValueOnce(new Error("路由快照不可用"));
    renderWorkbench();

    expect(await screen.findByRole("alert")).toHaveTextContent("路由快照不可用");
    fireEvent.click(screen.getByRole("button", { name: "重新加载" }));
    await waitFor(() => expect(load).toHaveBeenCalledTimes(2));
  });
});
