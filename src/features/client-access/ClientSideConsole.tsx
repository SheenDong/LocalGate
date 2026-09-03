import { Monitor, SquareTerminal, Undo2 } from "lucide-react";
import type { ClientModelCandidate, ClientView } from "../../lib/contracts";
import { deriveModelState, deriveOwnershipState, derivePrimaryAction } from "./clientAccessPresentation";
import { clientPresentation } from "./ClientFocusCard";

export interface ClientSideConsoleProps {
  clients: ClientView[];
  selectedClient: ClientView;
  selectedModels: ClientModelCandidate[];
  mappingCount: number;
  busyClientId: string | null;
  onSelect: (clientId: string) => void;
  onPrimaryAction: (client: ClientView, trigger: HTMLButtonElement) => void;
  onRestore: (client: ClientView) => void;
}

function stateDescription(client: ClientView, models: ClientModelCandidate[]) {
  if (client.error) return `${client.error}。请重新扫描后重试。`;
  if (client.partial) return "客户端接管不完整。请重新接管以修复配置。";
  if (!client.installed) return "未检测到客户端配置。可以先配置模型，安装后再接管。";
  if (!client.managed) {
    return `${client.name} 仍使用原配置。接管后，客户端配置与模型路由将由 LocalGate 管理。`;
  }

  const unavailableCount = models.filter((model) => model.state === "unavailable").length;
  if (unavailableCount > 0) {
    return `${unavailableCount} 个已发布模型没有可用供应商。客户端配置仍由 LocalGate 管理，请恢复供应商能力或调整模型组合。`;
  }
  if (models.some((model) => model.state === "pending_verification")) {
    return "客户端配置由 LocalGate 管理，部分已发布模型将在使用时完成验证。";
  }
  return "客户端配置由 LocalGate 管理，已发布模型可正常路由。";
}

function stateBadgeLabel(client: ClientView, models: ClientModelCandidate[], mappingCount: number) {
  if (client.id !== "claude" && client.id !== "claude_desktop") return deriveModelState(models).label;
  return mappingCount > 0 ? `${mappingCount} 个角色已映射` : "角色未映射";
}

function primaryAccessibleName(client: ClientView, label: string) {
  if (label === "配置模型") return `配置 ${client.name} 模型`;
  if (label === "映射模型") return `映射 ${client.name} 模型`;
  if (label === "重新接管") return `重新接管 ${client.name}`;
  return label;
}

export function ClientSideConsole({
  clients,
  selectedClient,
  selectedModels,
  mappingCount,
  busyClientId,
  onSelect,
  onPrimaryAction,
  onRestore,
}: ClientSideConsoleProps) {
  const ownership = deriveOwnershipState(selectedClient);
  const modelState = deriveModelState(selectedModels);
  const primaryAction = derivePrimaryAction(selectedClient);
  const isBusy = busyClientId === selectedClient.id;
  const interactionsDisabled = busyClientId !== null;
  const canRestore = selectedClient.managed && !selectedClient.partial && !selectedClient.error;

  return (
    <aside aria-label="客户端控制台" className="client-side-console">
      <div className="client-console-head">
        <strong>客户端</strong>
        <span>{clients.length} 个</span>
      </div>

      <div className="client-switcher-list">
        {clients.map((client) => {
          const presentation = clientPresentation(client.id);
          const selected = client.id === selectedClient.id;
          const rowModelCount = client.id === "claude" || client.id === "claude_desktop"
            ? client.mappingModelCount
            : (selected ? selectedModels.length : client.publishedModelCount);
          const rowOwnership = deriveOwnershipState(client).label;
          return (
            <button
              aria-label={`选择 ${client.name}`}
              aria-pressed={selected}
              className={`client-switcher-row${selected ? " is-selected" : ""}`}
              disabled={interactionsDisabled}
              key={client.id}
              onClick={() => onSelect(client.id)}
              type="button"
            >
              <span className={`client-switcher-logo${presentation.overlay ? ` client-switcher-logo--${presentation.overlay}` : ""}`}>
                <img alt="" src={presentation.logo} />
                {presentation.overlay === "terminal" && (
                  <span aria-hidden="true" className="client-logo-overlay client-logo-overlay--terminal">
                    <SquareTerminal size={9} strokeWidth={2.2} />
                  </span>
                )}
                {presentation.overlay === "desktop" && (
                  <span aria-hidden="true" className="client-logo-overlay client-logo-overlay--desktop">
                    <Monitor size={9} strokeWidth={2.2} />
                  </span>
                )}
              </span>
              <span className="client-switcher-copy">
                <strong title={client.name}>{client.name}</strong>
                <small title={(client.id === "claude" || client.id === "claude_desktop") ? `${rowModelCount} 个映射 · ${rowOwnership}` : `${rowModelCount} 个模型 · ${rowOwnership}`}>
                  {(client.id === "claude" || client.id === "claude_desktop") ? `${rowModelCount} 个映射` : `${rowModelCount} 个模型`} · {rowOwnership}
                </small>
              </span>
              <span aria-hidden="true" className="client-switcher-mark" />
            </button>
          );
        })}
      </div>

      <div aria-live="polite" className="client-command-zone">
        <div className="client-command-head">
          <span>当前状态</span>
          {canRestore && (
            <button
              aria-label={`恢复 ${selectedClient.name} 原配置`}
              className="client-restore-action"
              disabled={interactionsDisabled}
              onClick={() => onRestore(selectedClient)}
              title={`恢复 ${selectedClient.name} 原配置`}
              type="button"
            >
              <Undo2 aria-hidden="true" size={16} />
              <span>{isBusy ? "恢复中" : "恢复原配置"}</span>
            </button>
          )}
        </div>

        <div className="client-state-line">
          <span className={`client-state-badge is-${ownership.tone}`}>{ownership.label}</span>
          <span className={`client-state-badge is-${modelState.tone}`}>{stateBadgeLabel(selectedClient, selectedModels, mappingCount)}</span>
        </div>
        <p className="client-state-description">{stateDescription(selectedClient, selectedModels)}</p>
        <button
          aria-label={primaryAccessibleName(selectedClient, primaryAction.label)}
          className="button-primary client-primary-action"
          disabled={interactionsDisabled}
          onClick={(event) => onPrimaryAction(selectedClient, event.currentTarget)}
          type="button"
        >
          {isBusy ? "处理中" : primaryAction.label}
        </button>
      </div>
    </aside>
  );
}
