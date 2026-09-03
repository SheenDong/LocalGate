import type { ClientModelCandidate, SaveClientModelsResult } from "../../lib/contracts";

export function filterClientModels(candidates: ClientModelCandidate[], query: string, selected: Set<string>) {
  const normalized = query.trim().toLocaleLowerCase();
  return {
    visible: normalized
      ? candidates.filter((candidate) => candidate.exactModelId.toLocaleLowerCase().includes(normalized))
      : candidates,
    selected,
  };
}

export function reconcileSaveResult(draftSelected: Set<string>, result: SaveClientModelsResult) {
  const persistedSelected = new Set(result.publishedModelIds);
  return {
    persistedSelected,
    draftSelected: new Set([
      ...persistedSelected,
      ...[...draftSelected].filter((modelId) => result.failedModelIds.includes(modelId)),
    ]),
  };
}

export function sameSelection(left: Set<string>, right: Set<string>) {
  return left.size === right.size && [...left].every((modelId) => right.has(modelId));
}
