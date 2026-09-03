import { describe, expect, it } from "vitest";
import type { ClientModelCandidate, ClientView } from "../../lib/contracts";
import {
  chooseClientId,
  deriveModelState,
  deriveOwnershipState,
  derivePrimaryAction,
  selectedClientModels,
} from "./clientAccessPresentation";

const baseClient: ClientView = {
  id: "codex",
  name: "Codex",
  installed: true,
  managed: false,
  partial: false,
  path: "~/.codex/config.toml",
  protocol: "OpenAI 协议",
  error: undefined,
  publishedModelCount: 0,
  mappingModelCount: 0,
  unavailableModelCount: 0,
  configUpdatedAt: null,
};

function model(
  state: ClientModelCandidate["state"],
  selected = true,
): ClientModelCandidate {
  return {
    exactModelId: `model-${state}`,
    sourceProviderCount: 1,
    sourceProviderNames: ["供应商"],
    availableProviderCount: state === "ready" ? 1 : 0,
    availableProviderNames: state === "ready" ? ["供应商"] : [],
    selected,
    state,
    message: null,
  };
}

describe("client access presentation", () => {
  it("优先保持当前选择，否则选择已接管、已安装或第一项", () => {
    const clients = [
      { ...baseClient, id: "codex", name: "Codex", installed: false },
      { ...baseClient, id: "claude", name: "Claude CLI" },
      { ...baseClient, id: "opencode", name: "OpenCode", managed: true },
    ];

    expect(chooseClientId(clients, "claude")).toBe("claude");
    expect(chooseClientId(clients, null)).toBe("opencode");
    expect(
      chooseClientId(
        clients.map((item) => ({ ...item, managed: false })),
        null,
      ),
    ).toBe("claude");
    expect(
      chooseClientId(
        clients.map((item) => ({ ...item, managed: false, installed: false })),
        null,
      ),
    ).toBe("codex");
    expect(chooseClientId([], null)).toBeNull();
  });

  it("按错误、不完整、已接管、未接管和未安装派生归属", () => {
    expect(deriveOwnershipState({ ...baseClient, error: "读取失败" }).label).toBe("读取失败");
    expect(deriveOwnershipState({ ...baseClient, partial: true }).label).toBe("接管不完整");
    expect(deriveOwnershipState({ ...baseClient, managed: true }).label).toBe("已接管");
    expect(deriveOwnershipState(baseClient).label).toBe("未接管");
    expect(deriveOwnershipState({ ...baseClient, installed: false }).label).toBe("未安装");
  });

  it("区分未配置、不可用、待验证和全部可用", () => {
    expect(deriveModelState([]).label).toBe("未配置模型");
    expect(deriveModelState([model("pending_verification"), model("unavailable")]).label).toBe("模型不可用");
    expect(deriveModelState([model("pending_verification")]).label).toBe("模型待验证");
    expect(deriveModelState([model("ready")]).label).toBe("模型可用");
  });

  it("只返回已发布模型并派生真实主操作", () => {
    expect(selectedClientModels([model("ready"), model("pending_verification", false)])).toHaveLength(1);
    expect(derivePrimaryAction({ ...baseClient, name: "OpenCode" }).label).toBe("接管 OpenCode");
    expect(derivePrimaryAction({ ...baseClient, managed: true }).label).toBe("配置模型");
    expect(derivePrimaryAction({ ...baseClient, installed: false }).label).toBe("配置模型");
    expect(derivePrimaryAction({ ...baseClient, partial: true }).label).toBe("重新接管");
    expect(derivePrimaryAction({ ...baseClient, error: "读取失败" }).label).toBe("重新扫描");
  });
});
