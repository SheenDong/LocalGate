import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { GripVertical, Loader2, RefreshCw, Search, Shield } from "lucide-react";
import { commands } from "../../lib/commands";
import type {
  ClientModelCandidate,
  ClientView,
  Protocol,
  RoutingProviderView,
  RoutingPolicyView,
} from "../../lib/contracts";
import {
  reorderProviderAt,
  protocolForClient,
  providerRankLabel,
  routingProviderState,
  chooseRoutingModel,
} from "./clientRoutingView";
import { selectedClientModels } from "./clientAccessPresentation";

const routingLogoCache = new Map<string, string>();

function RoutingProviderLogo({ providerId, providerName, logoState, logoVersion }: {
  providerId: string;
  providerName: string;
  logoState: RoutingProviderView["logoState"];
  logoVersion: string | null;
}) {
  const [dataUrl, setDataUrl] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    if (logoState !== "Cached" || !logoVersion) {
      setDataUrl(null);
      return () => { active = false; };
    }
    const cacheKey = `${providerId}:${logoVersion}`;
    const cached = routingLogoCache.get(cacheKey);
    if (cached) {
      setDataUrl(cached);
      return () => { active = false; };
    }
    commands.readProviderLogo(providerId, logoVersion)
      .then((payload) => {
        if (!active || !payload) return;
        const next = `data:${payload.mimeType};base64,${payload.dataBase64}`;
        routingLogoCache.set(cacheKey, next);
        setDataUrl(next);
      })
      .catch(() => { if (active) setDataUrl(null); });
    return () => { active = false; };
  }, [logoState, logoVersion, providerId]);

  if (dataUrl) {
    return <img alt={`${providerName} Logo`} src={dataUrl} />;
  }
  return <span aria-hidden="true" className="provider-logo__globe" />;
}

export interface ClientRoutingWorkbenchProps {
  client: ClientView;
  models: ClientModelCandidate[];
  selectedModelId: string | null;
  onSelectedModelChange: (modelId: string) => void;
  refreshVersion: number;
}

function errorText(reason: unknown) {
  return reason instanceof Error ? reason.message : String(reason);
}

function protocolLabel(protocol: Protocol) {
  return protocol === "OpenAi" ? "OpenAI" : "Anthropic";
}

export function ClientRoutingWorkbench({
  client,
  models,
  selectedModelId,
  onSelectedModelChange,
  refreshVersion,
}: ClientRoutingWorkbenchProps) {
  const protocol = protocolForClient(client);
  const [modelId, setModelId] = useState(selectedModelId ?? "");
  const [policy, setPolicy] = useState<RoutingPolicyView | null>(null);
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [reloadNonce, setReloadNonce] = useState(0);
  const [dragProviderId, setDragProviderId] = useState<string | null>(null);
  const [dropIndex, setDropIndex] = useState<number | null>(null);
  const rowRefs = useRef<Array<HTMLLIElement | null>>([]);

  useEffect(() => {
    setModelId(selectedModelId?.trim() || chooseRoutingModel(models, null) || "");
  }, [client.id, models, selectedModelId]);

  useEffect(() => {
    const targetModel = modelId.trim();
    if (!targetModel) {
      setPolicy(null);
      setError("");
      setLoading(false);
      return;
    }
    let active = true;
    setLoading(true);
    setError("");
    commands
      .getRoutingPolicy(protocol, targetModel)
      .then((nextPolicy) => {
        if (active) setPolicy(nextPolicy);
      })
      .catch((reason) => {
        if (active) setError(errorText(reason));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [protocol, modelId, refreshVersion, reloadNonce]);

  const modelOptions = useMemo(() => selectedClientModels(models), [models]);
  const busy = loading || saving;
  const targetModel = modelId.trim();
  const ownerName = policy?.providers[0]?.providerName ?? null;
  const orderedProviders = policy?.providers ?? [];

  useEffect(() => {
    if (!dragProviderId) return;
    const cancelDrag = (event: globalThis.KeyboardEvent) => {
      if (event.key === "Escape") {
        setDragProviderId(null);
        setDropIndex(null);
      }
    };
    window.addEventListener("keydown", cancelDrag);
    return () => window.removeEventListener("keydown", cancelDrag);
  }, [dragProviderId]);

  function selectModel(nextModelId: string) {
    setModelId(nextModelId);
    onSelectedModelChange(nextModelId);
  }

  async function persist(nextOrder: string[], nextOwnerEnabled: boolean) {
    if (!policy || saving) return;
    setSaving(true);
    setError("");
    try {
      const nextPolicy = await commands.setRoutingProviderOrder(
        protocol,
        nextOrder,
        nextOwnerEnabled,
        targetModel || null,
      );
      setPolicy(nextPolicy);
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setSaving(false);
    }
  }

  function commitOrder(nextOrder: string[]) {
    if (!policy) return;
    if (nextOrder.some((providerId, index) => providerId !== policy.providers[index]?.providerId)) {
      void persist(nextOrder, policy.ownerEnabled);
    }
  }

  function readDropIndex(pointerY: number, providerCount: number) {
    const rows = rowRefs.current.slice(0, providerCount);
    for (let index = 0; index < rows.length; index += 1) {
      const row = rows[index];
      if (!row) continue;
      const rect = row.getBoundingClientRect();
      if (pointerY < rect.top + rect.height / 2) return index;
    }
    return rows.length;
  }


  function startProviderDrag(event: PointerEvent<HTMLButtonElement>, providerId: string, providerCount: number) {
    if (busy || !policy || (event.button !== undefined && event.button !== 0)) return;
    event.preventDefault();
    try {
      event.currentTarget.setPointerCapture(event.pointerId);
    } catch {
      setDragProviderId(providerId);
      return;
    }
    setDragProviderId(providerId);
    setDropIndex(readDropIndex(event.clientY, providerCount));
  }

  function moveProviderDrag(event: PointerEvent<HTMLButtonElement>, providerCount: number) {
    if (!dragProviderId) return;
    setDropIndex(readDropIndex(event.clientY, providerCount));
  }

  function dropProviderDrag(providerCount: number) {
    if (!policy || busy || !dragProviderId || dropIndex === null) {
      setDragProviderId(null);
      setDropIndex(null);
      return;
    }
    const nextOrder = reorderProviderAt(
      policy.providers.map((provider) => provider.providerId),
      dragProviderId,
      dropIndex,
    );
    setDragProviderId(null);
    setDropIndex(null);
    commitOrder(nextOrder);
  }

  function reorderWithKeyboard(event: KeyboardEvent<HTMLButtonElement>, providerId: string, index: number) {
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
    event.preventDefault();
    if (!policy || busy) return;
    const nextIndex = event.key === "ArrowUp" ? index - 1 : index + 1;
    if (nextIndex < 0 || nextIndex >= policy.providers.length) return;
    commitOrder(reorderProviderAt(
      policy.providers.map((provider) => provider.providerId),
      providerId,
      nextIndex,
    ));
  }

  function toggleOwner(enabled: boolean) {
    if (!policy || busy) return;
    void persist(
      policy.providers.map((provider) => provider.providerId),
      enabled,
    );
  }

  return (
    <section
      aria-busy={busy}
      aria-label="模型调用优先级"
      className="client-routing-workbench"
      data-protocol={protocol === "OpenAi" ? "openai" : "anthropic"}
    >
      <header className="client-routing-header">
        <div className="client-routing-title">
          <h2>模型调用优先级</h2>
          <p>先调整供应商顺序。打开 Owner 后，第 1 位供应商在可用时始终优先。</p>
        </div>
        <label className="client-routing-model-select">
          <span>当前模型</span>
          <span className="client-routing-select-shell">
            <Search aria-hidden="true" size={15} />
            <select
              aria-label="当前模型"
              disabled={busy}
              onChange={(event) => selectModel(event.target.value)}
              value={targetModel}
            >
              {modelOptions.map((model) => (
                <option key={model.exactModelId} value={model.exactModelId}>{model.exactModelId}</option>
              ))}
              {targetModel && !modelOptions.some((model) => model.exactModelId === targetModel) && (
                <option value={targetModel}>{targetModel}</option>
              )}
            </select>
          </span>
        </label>
      </header>

      {error && (
        <div className="client-routing-error" role="alert">
          <span>{error}</span>
          <button disabled={saving} onClick={() => setReloadNonce((value) => value + 1)} type="button">
            <RefreshCw aria-hidden="true" size={13} />重新加载
          </button>
        </div>
      )}

      {!targetModel ? (
        <div className="client-routing-empty">选择已发布模型后设置调用优先级</div>
      ) : loading && !policy ? (
        <div className="client-routing-empty"><Loader2 aria-hidden="true" className="client-routing-spin" size={20} /><strong>正在读取供应商优先级</strong></div>
      ) : policy && policy.providers.length > 0 ? (
        <>
          <div className={`client-routing-owner-strip${policy.ownerEnabled ? " is-on" : ""}`}>
            <Shield aria-hidden="true" className="client-routing-owner-icon" size={18} />
            <div className="client-routing-owner-copy">
              <strong>{policy.ownerEnabled && ownerName ? `服务可用时始终使用 ${ownerName}` : "未启用 Owner 策略"}</strong>
              <small>
                {policy.ownerEnabled && ownerName
                  ? `${ownerName} 是第 1 位供应商：故障切走，恢复后自动切回。`
                  : "不强制回到第 1 位，调用保持在当前可用供应商。"}
              </small>
            </div>
            <label className="client-routing-switch">
              <span>Owner 策略</span>
              <input
                aria-label="Owner 策略"
                checked={policy.ownerEnabled}
                disabled={busy}
                onChange={(event) => toggleOwner(event.target.checked)}
                role="switch"
                type="checkbox"
              />
              <span aria-hidden="true" className="client-routing-switch-track">
                {saving && <Loader2 aria-hidden="true" className="client-routing-spin" size={12} />}
              </span>
            </label>
          </div>

          <div className="client-routing-priority-shell">
            <ul className="client-routing-priority-list">
              {orderedProviders.map((provider, index) => {
                const availability = routingProviderState(policy, provider.providerId);
                const isOwner = policy.ownerEnabled && index === 0;
                return (
                  <li
                    className={[
                      isOwner ? "is-owner" : "",
                      dragProviderId === provider.providerId ? "is-dragging" : "",
                      dropIndex === index && dragProviderId ? "is-drop-before" : "",
                      dropIndex === index + 1 && dragProviderId && index === orderedProviders.length - 1 ? "is-drop-after" : "",
                    ].filter(Boolean).join(" ") || undefined}
                    key={provider.providerId}
                    ref={(node) => { rowRefs.current[index] = node; }}
                  >
                    <span aria-hidden="true" className="client-routing-provider-mark">
                      <RoutingProviderLogo
                        logoState={provider.logoState}
                        logoVersion={provider.logoVersion}
                        providerId={provider.providerId}
                        providerName={provider.providerName}
                      />
                    </span>
                    <span className="client-routing-provider-copy">
                      <strong title={provider.providerName}>{provider.providerName}</strong>
                      <span className={`client-routing-provider-status is-${availability.state}`} title={availability.detail}>
                        <i aria-hidden="true" className="client-routing-status-dot" />
                        {providerRankLabel(index, policy.ownerEnabled, availability.state)}
                      </span>
                    </span>
                    <button
                      aria-label={`${provider.providerName}，按上下箭头调整顺序，或拖拽`}
                      className="client-routing-row-actions"
                      disabled={busy}
                      onKeyDown={(event) => reorderWithKeyboard(event, provider.providerId, index)}
                      onPointerDown={(event) => startProviderDrag(event, provider.providerId, orderedProviders.length)}
                      onPointerMove={(event) => moveProviderDrag(event, orderedProviders.length)}
                      onPointerUp={() => dropProviderDrag(orderedProviders.length)}
                      type="button"
                    >
                      <GripVertical size={16} />
                    </button>
                  </li>
                );
              })}
            </ul>
          </div>
        </>
      ) : (
        <div className="client-routing-empty">尚未配置 {protocolLabel(protocol)} 供应商</div>
      )}
    </section>
  );
}
