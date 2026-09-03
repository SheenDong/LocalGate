import { useEffect, useRef } from "react";
import { ChevronDown, Monitor, SquareTerminal } from "lucide-react";
import codexLogo from "../../../docs/design/assets/codex.png";
import claudeLogo from "../../../docs/design/assets/claude.png";
import opencodeLogo from "../../../docs/design/assets/opencode.png";
import type { ClientModelCandidate, ClientModelMapping, ClientView } from "../../lib/contracts";
import { selectedClientModels } from "./clientAccessPresentation";

const clientPresentations = {
  codex: { logo: codexLogo, mark: "O", capability: "Responses API", tone: "openai", overlay: null },
  claude: { logo: claudeLogo, mark: "A", capability: "Messages API", tone: "anthropic", overlay: "terminal" },
  claude_desktop: { logo: claudeLogo, mark: "A", capability: "Messages API", tone: "anthropic", overlay: "desktop" },
  opencode: { logo: opencodeLogo, mark: "O", capability: "Chat Completions", tone: "openai", overlay: null },
} as const;

const mappingRoles = [
  { id: "sonnet", name: "Sonnet", detail: "默认角色" },
  { id: "fable", name: "Fable", detail: "低延迟场景" },
  { id: "opus", name: "Opus", detail: "高能力场景" },
  { id: "haiku", name: "Haiku", detail: "轻量任务" },
] as const;

export function clientPresentation(clientId: string) {
  return clientPresentations[clientId as keyof typeof clientPresentations] ?? clientPresentations.codex;
}

const modelStateCopy: Record<ClientModelCandidate["state"], string> = {
  ready: "可用",
  pending_verification: "待验证",
  unavailable: "不可用",
};

export interface ClientFocusCardProps {
  client: ClientView;
  models: ClientModelCandidate[];
  mappings?: ClientModelMapping[];
  defaultRole?: string;
  selectedModelId: string | null;
  loading: boolean;
  error: string;
  expanded: boolean;
  onExpandedChange: (expanded: boolean) => void;
  onModelSelect: (modelId: string) => void;
  onRetry: () => void;
}

export function ClientFocusCard({
  client,
  models,
  mappings = [],
  defaultRole = "sonnet",
  selectedModelId,
  loading,
  error,
  expanded,
  onExpandedChange,
  onModelSelect,
  onRetry,
}: ClientFocusCardProps) {
  const listRef = useRef<HTMLUListElement>(null);
  const presentation = clientPresentation(client.id);
  const published = selectedClientModels(models);
  const visibleModels = expanded ? published : published.slice(0, 4);
  const hiddenCount = Math.max(0, published.length - 4);
  const isEmpty = !loading && !error && published.length === 0;
  const isMappingClient = client.id === "claude" || client.id === "claude_desktop";
  const mappingByRole = new Map(mappings.map((mapping) => [mapping.role, mapping.modelId]));
  const mappedCount = mappingRoles.filter((role) => mappingByRole.get(role.id)).length;

  useEffect(() => {
    if (!expanded && listRef.current) listRef.current.scrollTop = 0;
  }, [expanded]);

  return (
    <article className={`client-focus-card${isMappingClient ? " is-mapping" : ""}`}>
      <div className="client-focus-identity">
        <div className="client-focus-client">
          <span className="client-focus-logo">
            <img alt={client.name} src={presentation.logo} />
            {presentation.overlay === "terminal" && (
              <span aria-hidden="true" className="client-logo-overlay client-logo-overlay--terminal">
                <SquareTerminal size={10} strokeWidth={2.2} />
              </span>
            )}
            {presentation.overlay === "desktop" && (
              <span aria-hidden="true" className="client-logo-overlay client-logo-overlay--desktop">
                <Monitor size={10} strokeWidth={2.2} />
              </span>
            )}
          </span>
          <div className="client-focus-client-copy">
            <h2>{client.name}</h2>
            <p className="mono" title={client.path}>{client.path}</p>
          </div>
        </div>
        <span className={`client-focus-protocol client-focus-protocol--${presentation.tone}`}>
          <i aria-hidden="true" />
          {presentation.capability}
        </span>
      </div>

      {isMappingClient ? (
        <section aria-label={`${client.name} 角色模型映射`} className="client-focus-models client-focus-mapping">
          <div className="client-focus-models-head">
            <strong>角色模型映射</strong>
            <span>状态</span>
          </div>
          <div className="client-focus-mapping-list">
            {mappingRoles.map((role) => {
              const modelId = mappingByRole.get(role.id) ?? "";
              const isDefault = role.id === defaultRole;
              return (
                <div className={`client-focus-mapping-row${isDefault ? " is-default" : ""}${modelId ? "" : " is-unmapped"}`} key={role.id}>
                  <span className="client-focus-mapping-role">
                    <strong>{role.name}</strong>
                    <small>{role.detail}</small>
                  </span>
                  <span className="client-focus-mapping-model mono" title={modelId || undefined}>{modelId || "未映射"}</span>
                  <span className="client-focus-mapping-state"><i aria-hidden="true" />{modelId ? "已映射" : "未映射"}</span>
                </div>
              );
            })}
          </div>
        </section>
      ) : (
        <section className={`client-focus-models${expanded ? " is-expanded" : ""}${isEmpty ? " is-empty" : ""}`}>
          {!isEmpty && (
            <div className="client-focus-models-head">
              <span>当前配置模型</span>
              <span>状态</span>
            </div>
          )}
          <div className="client-focus-model-viewport">
            {loading ? (
              <div className="client-focus-model-message" role="status">正在读取模型</div>
            ) : error ? (
              <div className="client-focus-model-message is-error">
                <span role="alert">{error}</span>
                <button onClick={onRetry} type="button">重新加载</button>
              </div>
            ) : published.length === 0 ? (
              <div aria-live="polite" className="client-focus-empty">
                <span aria-hidden="true" className="client-focus-empty__core" />
                <div className="client-focus-empty__copy">
                  <strong>尚未发布模型</strong>
                  <span>在下方模型路由中发布第一个模型。</span>
                </div>
              </div>
            ) : (
              <ul
                aria-label={`${client.name} 当前配置模型`}
                className="client-focus-model-list"
                ref={listRef}
              >
                {visibleModels.map((model) => (
                  <li className={`client-focus-model-row${selectedModelId === model.exactModelId ? " is-selected" : ""}`} key={model.exactModelId}>
                    <button
                      aria-pressed={selectedModelId === model.exactModelId}
                      aria-label={`查看${model.exactModelId}路由`}
                      className="client-focus-model-select"
                      onClick={() => onModelSelect(model.exactModelId)}
                      type="button"
                    >
                      <span className="client-focus-model-copy">
                        <span className="client-focus-model-id mono" title={model.exactModelId}>{model.exactModelId}</span>
                        <span>{model.sourceProviderCount} 个供应商</span>
                      </span>
                      <span className={`client-focus-model-state is-${model.state}`}>
                        {modelStateCopy[model.state]}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>

          {hiddenCount > 0 && !loading && !error && (
            <button
              aria-expanded={expanded}
              aria-label={expanded ? "收起模型，上下滚动查看" : `另有 ${hiddenCount} 个模型，点击查看全部`}
              className="client-focus-model-toggle"
              onClick={() => onExpandedChange(!expanded)}
              type="button"
            >
              <span>
                {expanded ? "收起模型" : `另有 ${hiddenCount} 个模型`}
                <ChevronDown aria-hidden="true" size={14} />
              </span>
              <span>{expanded ? "上下滚动查看" : "点击查看全部"}</span>
            </button>
          )}
        </section>
      )}

      {isMappingClient ? (
        <footer className="client-focus-footer">
          <span>已映射角色</span>
          <strong>{mappedCount}</strong>
        </footer>
      ) : published.length > 0 ? (
        <footer className="client-focus-footer">
          <span>已发布模型</span>
          <strong>{published.length}</strong>
        </footer>
      ) : null}
    </article>
  );
}
