import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Check, Layers, Target, X } from "lucide-react";
import { DiscardChangesDialog } from "../../components/DiscardChangesDialog";
import { commands } from "../../lib/commands";
import type { ClientModelCandidate, ClientModelMapping, ClientView, SaveClientModelsResult } from "../../lib/contracts";

const roles = [
  { id: "sonnet", name: "Sonnet", detail: "Claude 的默认主力角色" },
  { id: "fable", name: "Fable", detail: "低延迟场景与快速反馈" },
  { id: "opus", name: "Opus", detail: "复杂推理与高能力场景" },
  { id: "haiku", name: "Haiku", detail: "轻量任务与快速补全" },
] as const;

export interface ClientMappingDrawerProps {
  client: ClientView;
  open: boolean;
  trigger: HTMLButtonElement | null;
  onClose: () => void;
  onSaved: (result: SaveClientModelsResult) => void;
}

function errorText(reason: unknown) {
  return reason instanceof Error ? reason.message : String(reason);
}

export function ClientMappingDrawer({ client, open, trigger, onClose, onSaved }: ClientMappingDrawerProps) {
  const [candidates, setCandidates] = useState<ClientModelCandidate[]>([]);
  const [persisted, setPersisted] = useState<ClientModelMapping[]>([]);
  const [persistedDefaultRole, setPersistedDefaultRole] = useState("sonnet");
  const [draft, setDraft] = useState<ClientModelMapping[]>([]);
  const [draftDefaultRole, setDraftDefaultRole] = useState("sonnet");
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [loadError, setLoadError] = useState("");
  const [reloadKey, setReloadKey] = useState(0);
  const [discardOpen, setDiscardOpen] = useState(false);
  const [closing, setClosing] = useState(false);
  const closingRef = useRef(false);
  const dialogRef = useRef<HTMLElement>(null);
  const dirty = JSON.stringify([draft, draftDefaultRole]) !== JSON.stringify([persisted, persistedDefaultRole]);
  const availableModels = useMemo(
    () => candidates.filter((candidate) => candidate.state === "ready" || draft.some((mapping) => mapping.modelId === candidate.exactModelId)),
    [candidates, draft],
  );
  const mappedCount = draft.filter((mapping) => mapping.modelId).length;

  useEffect(() => {
    if (!open) return;
    let active = true;
    setLoading(true);
    setLoadError("");
    setError("");
    setDiscardOpen(false);
    Promise.all([
      commands.listClientModelCandidates(client.id),
      commands.getClientModelMappings(client.id),
    ])
      .then(([modelCandidates, mappingSnapshot]) => {
        if (!active) return;
        const selected = mappingSnapshot.mappings.filter((mapping) => mapping.modelId);
        const defaultRole = roles.some((role) => role.id === mappingSnapshot.defaultRole)
          ? mappingSnapshot.defaultRole
          : "sonnet";
        setCandidates(modelCandidates);
        setPersisted(selected);
        setDraft(selected);
        setPersistedDefaultRole(defaultRole);
        setDraftDefaultRole(defaultRole);
      })
      .catch((reason) => {
        if (!active) return;
        setCandidates([]);
        setPersisted([]);
        setDraft([]);
        setLoadError(errorText(reason));
      })
      .finally(() => active && setLoading(false));
    return () => { active = false; };
  }, [client.id, open, reloadKey]);

  useEffect(() => {
    if (!open || loading) return;
    dialogRef.current?.querySelector<HTMLSelectElement>("select")?.focus();
  }, [loading, open]);

  function finishClose() {
    setDiscardOpen(false);
    onClose();
    queueMicrotask(() => trigger?.focus());
  }

  function beginClose() {
    if (saving || closingRef.current) return;
    closingRef.current = true;
    setClosing(true);
    window.setTimeout(finishClose, 180);
  }

  function requestClose() {
    if (saving || closingRef.current) return;
    if (dirty) {
      setDiscardOpen(true);
      return;
    }
    beginClose();
  }

  function updateMapping(role: string, modelId: string) {
    setDraft((current) => {
      const exists = current.some((mapping) => mapping.role === role);
      const next = exists
        ? current.map((mapping) => mapping.role === role ? { ...mapping, modelId } : mapping)
        : [...current, { role, modelId }];
      return roles.filter((role) => next.some((mapping) => mapping.role === role.id))
        .map((role) => next.find((mapping) => mapping.role === role.id)!);
    });
    setError("");
  }

  async function save() {
    setSaving(true);
    setError("");
    try {
      const result = await commands.saveClientModelMappings(client.id, draftDefaultRole, draft);
      setPersisted(draft);
      setPersistedDefaultRole(draftDefaultRole);
      onSaved(result);
      beginClose();
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setSaving(false);
    }
  }

  function handleDialogKeyDown(event: React.KeyboardEvent<HTMLElement>) {
    if (event.key === "Escape") {
      event.preventDefault();
      requestClose();
      return;
    }
    if (event.key !== "Tab") return;
    const focusable = dialogRef.current?.querySelectorAll<HTMLElement>(
      'button:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])',
    );
    if (!focusable?.length) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  }

  const host = document.getElementById("app-overlay-host");
  if (!open || !host) return null;

  return createPortal(
    <div className={`client-model-overlay${closing ? " is-closing" : ""}`} role="presentation">
      <button aria-label="关闭模型映射" className="client-model-overlay__scrim" onClick={requestClose} tabIndex={-1} type="button" />
      <aside
        aria-label={`${client.name} 模型映射`}
        aria-modal="true"
        className={`client-model-drawer client-mapping-drawer${closing ? " is-closing" : ""}`}
        onKeyDown={handleDialogKeyDown}
        ref={dialogRef}
        role="dialog"
      >
        <header className="client-model-drawer__head">
          <div><h2>{client.name} 模型映射</h2><p>把调用角色映射到已验证的实际模型 ID。</p></div>
          <button aria-label="关闭" className="client-drawer-icon" onClick={requestClose} title="关闭" type="button"><X aria-hidden="true" size={18} /></button>
        </header>
        <div className="client-model-drawer__tools">
          <div className="client-model-selection-summary">
            <strong>默认角色</strong>
            <span>已映射 {mappedCount} / 4</span>
          </div>
          <label className="client-mapping-default">
            <span className="client-mapping-select">
              <Target aria-hidden="true" size={16} />
              <select aria-label="默认角色" disabled={loading || saving} onChange={(event) => setDraftDefaultRole(event.target.value)} value={draftDefaultRole}>
                {roles.map((role) => <option key={role.id} value={role.id}>{role.name}</option>)}
              </select>
            </span>
          </label>
        </div>
        {(loadError || error) && <p className="client-model-error" role="alert">{loadError || error}</p>}
        <div aria-busy={loading || saving} className="client-mapping-list">
          {loading ? (
            <div className="client-model-state"><strong>正在读取角色映射</strong></div>
          ) : loadError ? (
            <div className="client-model-state"><strong>映射加载失败</strong><p>请检查 LocalGate 状态后重新加载。</p><button className="button-secondary" onClick={() => setReloadKey((value) => value + 1)} type="button">重新加载</button></div>
          ) : availableModels.length === 0 ? (
            <div className="client-model-state"><strong>没有可映射模型</strong><p>请先在供应商页面完成 Anthropic Messages 模型验证。</p></div>
          ) : roles.map((role) => {
            const value = draft.find((mapping) => mapping.role === role.id)?.modelId ?? "";
            const isDefault = role.id === draftDefaultRole;
            return (
              <article className={`client-mapping-row${isDefault ? " is-default" : ""}`} key={role.id}>
                <div className="client-mapping-row-copy">
                  <strong>{role.name}</strong>
                  <small>{role.detail}</small>
                </div>
                <div className="client-mapping-row-control">
                  <span className="client-mapping-select">
                    <Layers aria-hidden="true" size={16} />
                    <select aria-label={`映射 ${role.name}`} disabled={loading || saving} onChange={(event) => updateMapping(role.id, event.target.value)} value={value}>
                      <option value="">未映射</option>
                      {availableModels.map((model) => <option key={model.exactModelId} value={model.exactModelId}>{model.exactModelId}</option>)}
                    </select>
                  </span>
                  <span className={`client-mapping-state${value ? " is-mapped" : " is-unmapped"}`}>
                    <i aria-hidden="true" />
                    {value ? (isDefault ? "已映射 · 默认角色" : "已映射") : "未映射"}
                  </span>
                </div>
              </article>
            );
          })}
        </div>
        <footer className="client-model-drawer__actions">
          <button className="button-secondary" disabled={saving} onClick={requestClose} type="button">取消</button>
          <button className="button-primary" disabled={loading || saving} onClick={save} type="button">
            <Check aria-hidden="true" size={17} />{saving ? "正在保存" : "保存并更新"}
          </button>
        </footer>
      </aside>
      {discardOpen && <DiscardChangesDialog onCancel={() => setDiscardOpen(false)} onConfirm={finishClose} />}
    </div>,
    host,
  );
}
