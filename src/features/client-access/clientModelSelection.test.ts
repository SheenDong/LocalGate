import type { ClientModelCandidate, SaveClientModelsResult } from "../../lib/contracts";
import { filterClientModels, reconcileSaveResult } from "./clientModelSelection";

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
    sourceProviderCount: 1,
    sourceProviderNames: ["阿里百炼"],
    availableProviderCount: 0,
    availableProviderNames: [],
    selected: true,
    state: "pending_verification",
    message: "等待具体模型验证",
  },
];

describe("client model selection", () => {
  it("搜索不会清除不可见的已选模型", () => {
    const selected = new Set(["gpt-5.6-sol", "qwen-3.8"]);
    const result = filterClientModels(candidates, "gpt", selected);

    expect(result.visible.map((candidate) => candidate.exactModelId)).toEqual(["gpt-5.6-sol"]);
    expect(result.selected).toEqual(selected);
  });

  it("部分失败保留失败项草稿", () => {
    const draft = new Set(["gpt-5.6-sol", "qwen-3.8"]);
    const result = reconcileSaveResult(draft, {
      clientId: "codex",
      publishedModelIds: ["gpt-5.6-sol"],
      failedModelIds: ["qwen-3.8"],
      configUpdatedAt: null,
    } satisfies SaveClientModelsResult);

    expect(result.persistedSelected).toEqual(new Set(["gpt-5.6-sol"]));
    expect(result.draftSelected).toEqual(new Set(["gpt-5.6-sol", "qwen-3.8"]));
  });
});
