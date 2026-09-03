import type { ClientModelCandidate, ClientView, RoutingPolicyView } from "../../lib/contracts";
import {
  chooseRoutingModel,
  reorderProviderAt,
  protocolForClient,
  providerRankLabel,
  routingProviderState,
} from "./clientRoutingView";

const client: ClientView = {
  id: "codex",
  name: "Codex",
  installed: true,
  managed: true,
  partial: false,
  path: "/Users/test/.codex/config.toml",
  protocol: "openai",
  publishedModelCount: 2,
  mappingModelCount: 0,
  unavailableModelCount: 0,
  configUpdatedAt: null,
};

const models: ClientModelCandidate[] = [
  {
    exactModelId: "model-a",
    sourceProviderCount: 2,
    sourceProviderNames: ["供应商 A", "供应商 B"],
    availableProviderCount: 2,
    availableProviderNames: ["供应商 A", "供应商 B"],
    selected: true,
    state: "ready",
    message: null,
  },
  {
    exactModelId: "model-b",
    sourceProviderCount: 1,
    sourceProviderNames: ["供应商 B"],
    availableProviderCount: 1,
    availableProviderNames: ["供应商 B"],
    selected: true,
    state: "ready",
    message: null,
  },
];

function policy(ownerEnabled = false): RoutingPolicyView {
  return {
    protocol: "OpenAi",
    ownerEnabled,
    providers: [
      { providerId: "a", providerName: "供应商 A", logoState: "Missing", logoVersion: null, priority: 10, capabilities: ["openai_responses"] },
      { providerId: "b", providerName: "供应商 B", logoState: "Missing", logoVersion: null, priority: 20, capabilities: ["openai_responses"] },
      { providerId: "c", providerName: "供应商 C", logoState: "Missing", logoVersion: null, priority: 30, capabilities: [] },
    ],
    model: {
      exactModelId: "model-a",
      chains: [{
        capability: "openai_responses",
        providerIds: ["a", "b"],
        providerNames: ["供应商 A", "供应商 B"],
        excluded: [
          { providerId: "c", providerName: "供应商 C", reason: "Responses API 未验证" },
        ],
      }],
    },
    priorityWarning: null,
  };
}

describe("client routing view", () => {
  it("按客户端协议选择路由协议", () => {
    expect(protocolForClient({ ...client, protocol: "openai" })).toBe("OpenAi");
    expect(protocolForClient({ ...client, protocol: "anthropic" })).toBe("Anthropic");
  });

  it("保留仍已发布的当前模型，否则选择首个已发布模型", () => {
    expect(chooseRoutingModel(models, "model-b")).toBe("model-b");
    expect(chooseRoutingModel(models, "missing")).toBe("model-a");
    expect(chooseRoutingModel([], "model-a")).toBeNull();
  });

  it("拖拽供应商到目标位置时不修改原数组且不越界", () => {
    const order = ["a", "b", "c"];
    expect(reorderProviderAt(order, "b", 0)).toEqual(["b", "a", "c"]);
    expect(reorderProviderAt(order, "a", 3)).toEqual(["b", "c", "a"]);
    expect(reorderProviderAt(order, "a", 1)).toEqual(order);
    expect(reorderProviderAt(order, "missing", 0)).toEqual(order);
    expect(order).toEqual(["a", "b", "c"]);
  });

  it("按真实候选链和排除原因推导供应商可用状态", () => {
    const view = policy();
    expect(routingProviderState(view, "a").state).toBe("available");
    expect(routingProviderState(view, "b").detail).toBe("可用");
    expect(routingProviderState(view, "c")).toEqual({ state: "pending", detail: "待验证" });

    const failed = policy();
    failed.model!.chains[0].excluded[0].reason = "模型验证未通过：401";
    expect(routingProviderState(failed, "c").state).toBe("unavailable");
  });

  it("Owner 开启时第 1 位显示 Owner，其余显示备用位次", () => {
    expect(providerRankLabel(0, true, "available")).toBe("Owner · 可用");
    expect(providerRankLabel(0, false, "available")).toBe("第 1 位 · 可用");
    expect(providerRankLabel(2, true, "pending")).toBe("第 3 位 · 备用 · 待验证");
  });
});
