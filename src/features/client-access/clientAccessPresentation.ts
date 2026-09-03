import type { ClientModelCandidate, ClientView } from "../../lib/contracts";

export type ClientTone = "success" | "neutral" | "warning" | "danger";

export interface ClientStateView {
  label: string;
  tone: ClientTone;
}

export interface ClientPrimaryActionView {
  kind: "models" | "reload";
  label: string;
}

export function chooseClientId(clients: ClientView[], currentId: string | null) {
  if (currentId && clients.some((client) => client.id === currentId)) {
    return currentId;
  }
  return clients.find((client) => client.managed)?.id
    ?? clients.find((client) => client.installed)?.id
    ?? clients[0]?.id
    ?? null;
}

export function selectedClientModels(candidates: ClientModelCandidate[]) {
  return candidates.filter((candidate) => candidate.selected);
}

export function deriveOwnershipState(client: ClientView): ClientStateView {
  if (client.error) return { label: "读取失败", tone: "danger" };
  if (client.partial) return { label: "接管不完整", tone: "warning" };
  if (client.managed) return { label: "已接管", tone: "success" };
  if (client.installed) return { label: "未接管", tone: "neutral" };
  return { label: "未安装", tone: "neutral" };
}

export function deriveModelState(models: ClientModelCandidate[]): ClientStateView {
  if (models.length === 0) return { label: "未配置模型", tone: "neutral" };
  if (models.some((model) => model.state === "unavailable")) {
    return { label: "模型不可用", tone: "danger" };
  }
  if (models.some((model) => model.state === "pending_verification")) {
    return { label: "模型待验证", tone: "warning" };
  }
  return { label: "模型可用", tone: "success" };
}

export function derivePrimaryAction(client: ClientView): ClientPrimaryActionView {
  if (client.error) return { kind: "reload", label: "重新扫描" };
  if (client.partial) return { kind: "models", label: "重新接管" };
  if (client.id === "claude" || client.id === "claude_desktop") {
    return { kind: "models", label: client.managed || !client.installed ? "映射模型" : `接管 ${client.name}` };
  }
  if (client.managed || !client.installed) return { kind: "models", label: "配置模型" };
  return { kind: "models", label: `接管 ${client.name}` };
}
