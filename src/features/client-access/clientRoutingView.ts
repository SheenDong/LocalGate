import type {
  ClientModelCandidate,
  ClientView,
  Protocol,
  RoutingPolicyView,
} from "../../lib/contracts";
import { selectedClientModels } from "./clientAccessPresentation";

export function protocolForClient(client: ClientView): Protocol {
  return client.protocol.toLowerCase().includes("anthropic") ? "Anthropic" : "OpenAi";
}

export function chooseRoutingModel(models: ClientModelCandidate[], current: string | null) {
  const published = selectedClientModels(models).map((model) => model.exactModelId);
  if (current && published.includes(current)) return current;
  return published[0] ?? null;
}

export function reorderProviderAt(order: string[], providerId: string, insertionIndex: number) {
  const fromIndex = order.indexOf(providerId);
  if (fromIndex < 0) return [...order];
  const boundedIndex = Math.max(0, Math.min(order.length, insertionIndex));
  const targetIndex = boundedIndex > fromIndex ? boundedIndex - 1 : boundedIndex;
  if (targetIndex === fromIndex) return [...order];
  const next = order.filter((id) => id !== providerId);
  next.splice(targetIndex, 0, providerId);
  return next;
}

export type RoutingProviderAvailability = "available" | "pending" | "unavailable";

export interface RoutingProviderState {
  state: RoutingProviderAvailability;
  detail: string;
}

export function routingProviderState(
  policy: RoutingPolicyView,
  providerId: string,
): RoutingProviderState {
  const chains = policy.model?.chains ?? [];
  if (chains.some((chain) => chain.providerIds.includes(providerId))) {
    return { state: "available", detail: "可用" };
  }
  const reason = chains
    .flatMap((chain) => chain.excluded)
    .find((excluded) => excluded.providerId === providerId)
    ?.reason;
  if (!reason || reason.includes("未验证") || reason.includes("尚未验证")) {
    return { state: "pending", detail: "待验证" };
  }
  return { state: "unavailable", detail: reason };
}

export function providerRankLabel(
  index: number,
  ownerEnabled: boolean,
  availability: RoutingProviderAvailability,
) {
  const stateLabel = availability === "available" ? "可用" : availability === "pending" ? "待验证" : "不可用";
  if (index === 0) {
    return ownerEnabled ? `Owner · ${stateLabel}` : `第 1 位 · ${stateLabel}`;
  }
  return `第 ${index + 1} 位 · 备用 · ${stateLabel}`;
}
