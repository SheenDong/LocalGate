import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Check, PackageOpen, Search, X } from "lucide-react";
import { DiscardChangesDialog } from "../../components/DiscardChangesDialog";
import { commands } from "../../lib/commands";
import type { ClientModelCandidate, ClientView, SaveClientModelsResult } from "../../lib/contracts";
import { filterClientModels, reconcileSaveResult, sameSelection } from "./clientModelSelection";

export interface ClientModelDrawerProps {
  client: ClientView;
  open: boolean;
  trigger: HTMLButtonElement | null;
  onClose: () => void;
  onSaved: (result: SaveClientModelsResult) => void;
}

function stateCopy(candidate: ClientModelCandidate) {
  if (candidate.state === "ready") return { label: "可发布", detail: `${candidate.availableProviderCount} 个可用供应商`, tone: "ready" };
  if (candidate.state === "pending_verification") return { label: "待验证", detail: "保存时验证", tone: "pending" };
  return { label: "不可用", detail: candidate.message || "没有可用供应商", tone: "error" };
}

function sourceCopy(candidate: ClientModelCandidate) {
  if (candidate.state === "ready") return `可用来源：${candidate.availableProviderNames.join("、")}`;
  if (candidate.state === "pending_verification") return `发现于：${candidate.sourceProviderNames.join("、")}`;
  return "暂无可用来源";
}

function errorText(reason: unknown) {
  return reason instanceof Error ? reason.message : String(reason);
}

export function ClientModelDrawer(props: ClientModelDrawerProps) {
  const [candidates, setCandidates] = useState<ClientModelCandidate[]>([]);
  const [persisted, setPersisted] = useState<Set<string>>(new Set());
  const [draft, setDraft] = useState<Set<string>>(new Set());
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [loadError, setLoadError] = useState("");
  const [reloadKey, setReloadKey] = useState(0);
  const [discardOpen, setDiscardOpen] = useState(false);
  const [closing, setClosing] = useState(false);
  const closingRef = useRef(false);
  const searchRef = useRef<HTMLInputElement>(null);
  const dialogRef = useRef<HTMLElement>(null);
  const dirty = !sameSelection(persisted, draft);

  useEffect(() => {
    if (!props.open) return;
    let active = true;
    setLoading(true);
    setLoadError("");
    setError("");
    setQuery("");
    setDiscardOpen(false);
    commands
      .listClientModelCandidates(props.client.id)
      .then((items) => {
        if (!active) return;
        const selected = new Set(items.filter((candidate) => candidate.selected).map((candidate) => candidate.exactModelId));
        setCandidates(items);
        setPersisted(selected);
        setDraft(new Set(selected));
      })
      .catch((reason) => {
        if (!active) return;
        setCandidates([]);
        setLoadError(errorText(reason));
      })
      .finally(() => active && setLoading(false));
    return () => {
      active = false;
    };
  }, [props.client.id, props.open, reloadKey]);

  useEffect(() => {
    if (!props.open || loading) return;
    searchRef.current?.focus();
  }, [loading, props.open]);

  const visible = useMemo(
    () => filterClientModels(candidates, query, draft).visible,
    [candidates, draft, query],
  );

  function finishClose() {
    setDiscardOpen(false);
    props.onClose();
    queueMicrotask(() => props.trigger?.focus());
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

  function cancelDiscard() {
    setDiscardOpen(false);
    queueMicrotask(() => searchRef.current?.focus());
  }

  function toggle(candidate: ClientModelCandidate) {
    setDraft((current) => {
      const next = new Set(current);
      if (next.has(candidate.exactModelId)) next.delete(candidate.exactModelId);
      else next.add(candidate.exactModelId);
      return next;
    });
    setError("");
  }

  async function save() {
    setSaving(true);
    setError("");
    try {
      const ordered = candidates.map((candidate) => candidate.exactModelId).filter((modelId) => draft.has(modelId));
      const result = await commands.saveClientModelPublications(props.client.id, ordered);
      const reconciled = reconcileSaveResult(draft, result);
      setPersisted(reconciled.persistedSelected);
      setDraft(reconciled.draftSelected);
      props.onSaved(result);
      if (result.failedModelIds.length > 0) {
        setQuery("");
        setError(`${result.failedModelIds.length} 个模型验证失败，草稿已保留`);
        return;
      }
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
      'button:not([disabled]), input:not([disabled]), [tabindex]:not([tabindex="-1"])',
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
  if (!props.open || !host) return null;

  return createPortal(
    <div className={`client-model-overlay${closing ? " is-closing" : ""}`} role="presentation">
      <button aria-label="关闭模型配置" className="client-model-overlay__scrim" onClick={requestClose} tabIndex={-1} type="button" />
      <aside
        aria-label={`${props.client.name} 的模型`}
        aria-modal="true"
        className={`client-model-drawer${closing ? " is-closing" : ""}`}
        onKeyDown={handleDialogKeyDown}
        ref={dialogRef}
        role="dialog"
      >
        <header className="client-model-drawer__head">
          <div><h2>{props.client.name} 的模型</h2><p>仅显示已配置实际 API 能力的候选模型</p></div>
          <button aria-label="关闭" className="client-drawer-icon" onClick={requestClose} title="关闭" type="button"><X aria-hidden="true" size={18} /></button>
        </header>
        <div className="client-model-drawer__tools">
          <label className="client-model-search">
            <Search aria-hidden="true" size={17} />
            <span className="sr-only">搜索模型</span>
            <input aria-label="搜索模型" disabled={loading} onChange={(event) => setQuery(event.target.value)} placeholder="搜索模型 ID" ref={searchRef} role="searchbox" value={query} />
          </label>
          <div className="client-model-selection-summary"><strong>已选择 {draft.size} 个</strong><span>相同模型只显示一次</span></div>
          {(loadError || error) && <p className="client-model-error" role="alert">{loadError || error}</p>}
        </div>
        <div aria-busy={loading || saving} className="client-model-list">
          {loading ? (
            <div className="client-model-state"><strong>正在读取模型</strong></div>
          ) : loadError ? (
            <div className="client-model-state"><strong>模型加载失败</strong><p>请检查 LocalGate 状态后重新加载。</p><button aria-label="重新加载候选模型" className="button-secondary" onClick={() => setReloadKey((value) => value + 1)} type="button">重新加载</button></div>
          ) : candidates.length === 0 && !error ? (
            <div className="client-model-state"><PackageOpen aria-hidden="true" size={28} /><strong>没有可配置模型</strong><p>请先在供应商页面完成对应 API 能力和模型验证。</p></div>
          ) : visible.length === 0 ? (
            <div className="client-model-state"><strong>无匹配项</strong><p>已选择的模型不会被清除。</p></div>
          ) : (
            visible.map((candidate) => {
              const state = stateCopy(candidate);
              const source = sourceCopy(candidate);
              const checked = draft.has(candidate.exactModelId);
              const disabled = saving || (candidate.state === "unavailable" && !checked);
              return (
                <label className={`client-model-row client-model-row--${state.tone}`} key={candidate.exactModelId}>
                  <input checked={checked} disabled={disabled} onChange={() => toggle(candidate)} type="checkbox" />
                  <span className="client-model-row__copy"><strong title={candidate.exactModelId}>{candidate.exactModelId}</strong><small title={source}>{source}</small></span>
                  <span className="client-model-row__state"><strong>{state.label}</strong><small>{state.detail}</small></span>
                </label>
              );
            })
          )}
        </div>
        <footer className="client-model-drawer__actions">
          <button className="button-secondary" disabled={saving} onClick={requestClose} type="button">取消</button>
          <button className="button-primary" disabled={loading || saving} onClick={save} type="button"><Check aria-hidden="true" size={17} />{saving ? "正在保存" : "保存并更新"}</button>
        </footer>
      </aside>
      {discardOpen && <DiscardChangesDialog onCancel={cancelDiscard} onConfirm={finishClose} />}
    </div>,
    host,
  );
}
