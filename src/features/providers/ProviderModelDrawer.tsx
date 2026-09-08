import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Check, CircleAlert, ListX, LoaderCircle, Plus, RefreshCw, Search, Trash2, X } from "lucide-react";
import { DiscardChangesDialog } from "../../components/DiscardChangesDialog";
import type { ProviderModelDraft, Protocol } from "../../lib/contracts";

export type ProviderCatalogState = "idle" | "loading" | "success" | "unsupported" | "error";

export interface ProviderModelDrawerProps {
  catalogError: string;
  catalogState: ProviderCatalogState;
  discovered: ProviderModelDraft[];
  onApply: (models: ProviderModelDraft[]) => void;
  onClose: () => void;
  onRefresh: () => void | Promise<void>;
  open: boolean;
  protocol: Protocol;
  selected: ProviderModelDraft[];
  trigger: HTMLButtonElement | null;
}

function protocolLabel(protocol: Protocol) {
  return protocol === "OpenAi" ? "OpenAI" : "Anthropic";
}

function sameSelection(left: Set<string>, right: Set<string>) {
  return left.size === right.size && [...left].every((id) => right.has(id));
}

export function ProviderModelDrawer(props: ProviderModelDrawerProps) {
  const [draft, setDraft] = useState<Set<string>>(new Set());
  const [query, setQuery] = useState("");
  const [tab, setTab] = useState<"discovered" | "manual">("discovered");
  const [manual, setManual] = useState<ProviderModelDraft[]>([]);
  const [manualInput, setManualInput] = useState("");
  const [manualFeedback, setManualFeedback] = useState("");
  const [discardOpen, setDiscardOpen] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  const manualInputRef = useRef<HTMLInputElement>(null);
  const dialogRef = useRef<HTMLElement>(null);
  const selectedIds = useMemo(() => new Set(props.selected.map((model) => model.id)), [props.selected]);

  useEffect(() => {
    if (!props.open) return;
    setDraft(new Set(props.selected.map((model) => model.id)));
    setQuery("");
    setManual(props.selected.filter((model) => model.source === "manual"));
    setManualInput("");
    setManualFeedback("");
    setDiscardOpen(false);
    const initialTab = props.catalogState === "unsupported" ? "manual" : "discovered";
    setTab(initialTab);
    queueMicrotask(() => initialTab === "manual" ? manualInputRef.current?.focus() : searchRef.current?.focus());
  }, [props.open, props.protocol]);

  useEffect(() => {
    if (props.open && props.catalogState === "unsupported") selectTab("manual");
  }, [props.catalogState, props.open]);

  const candidates = useMemo(() => {
    const byId = new Map<string, ProviderModelDraft>();
    props.selected.forEach((model) => byId.set(model.id, model));
    props.discovered.forEach((model) => byId.set(model.id, model));
    manual.forEach((model) => byId.set(model.id, model));
    return [...byId.values()];
  }, [manual, props.discovered, props.selected]);
  const visible = useMemo(() => {
    const normalized = query.trim().toLocaleLowerCase();
    return normalized ? candidates.filter((model) => model.id.toLocaleLowerCase().includes(normalized)) : candidates;
  }, [candidates, query]);
  const dirty = !sameSelection(selectedIds, draft);

  function finishClose() {
    setDiscardOpen(false);
    props.onClose();
    queueMicrotask(() => props.trigger?.focus());
  }

  function requestClose() {
    if (dirty) {
      setDiscardOpen(true);
      return;
    }
    finishClose();
  }

  function cancelDiscard() {
    setDiscardOpen(false);
    queueMicrotask(() => tab === "manual" ? manualInputRef.current?.focus() : searchRef.current?.focus());
  }

  function toggle(modelId: string) {
    setDraft((current) => {
      const next = new Set(current);
      if (next.has(modelId)) next.delete(modelId);
      else next.add(modelId);
      return next;
    });
  }

  function selectTab(next: "discovered" | "manual") {
    setTab(next);
    queueMicrotask(() => next === "manual" ? manualInputRef.current?.focus() : searchRef.current?.focus());
  }

  function addManual() {
    const id = manualInput.trim();
    if (!id) {
      setManualFeedback("请输入模型 ID。");
      return;
    }
    if (draft.has(id)) {
      setManualFeedback("该模型已在接入集合中。");
      return;
    }
    const model: ProviderModelDraft = { protocol: props.protocol, id, source: "manual" };
    setManual((current) => [...current.filter((item) => item.id !== id), model]);
    setDraft((current) => new Set(current).add(id));
    setManualInput("");
    setManualFeedback(`已添加 ${id}`);
    queueMicrotask(() => manualInputRef.current?.focus());
  }

  function removeManual(modelId: string) {
    setManual((current) => current.filter((model) => model.id !== modelId));
    setDraft((current) => {
      const next = new Set(current);
      next.delete(modelId);
      return next;
    });
    setManualFeedback(`已删除 ${modelId}`);
  }

  function apply() {
    props.onApply(candidates.filter((model) => draft.has(model.id)));
    finishClose();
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
    <div className="client-model-overlay" role="presentation">
      <button aria-label="关闭模型配置" className="client-model-overlay__scrim" onClick={requestClose} tabIndex={-1} type="button" />
      <aside
        aria-label={`${protocolLabel(props.protocol)} 接入模型`}
        aria-modal="true"
        className="client-model-drawer"
        onKeyDown={handleDialogKeyDown}
        ref={dialogRef}
        role="dialog"
      >
        <header className="client-model-drawer__head">
          <div><h2>{protocolLabel(props.protocol)} 接入模型</h2><p>使用模型直接映射或自定义模型，也可以暂不接入模型</p></div>
          <button aria-label="关闭" className="client-drawer-icon" onClick={requestClose} title="关闭" type="button"><X aria-hidden="true" size={18} /></button>
        </header>
        <div className="client-model-drawer__tools">
          <div aria-live="polite" className="client-model-selection-summary"><strong>已选择 {draft.size} 个</strong><span>已发现 {props.discovered.length} 个</span></div>
          <div aria-label="模型来源" className="provider-onboarding-tabs" role="tablist">
            <button aria-selected={tab === "discovered"} className={tab === "discovered" ? "is-active" : ""} onClick={() => selectTab("discovered")} role="tab" tabIndex={tab === "discovered" ? 0 : -1} type="button">模型直接映射</button>
            <button aria-selected={tab === "manual"} className={tab === "manual" ? "is-active" : ""} onClick={() => selectTab("manual")} role="tab" tabIndex={tab === "manual" ? 0 : -1} type="button">自定义模型</button>
          </div>
          {tab === "discovered" && <label className="client-model-search">
              <Search aria-hidden="true" size={17} />
              <span className="sr-only">搜索模型</span>
              <input aria-label="搜索模型" disabled={props.catalogState === "loading"} onChange={(event) => setQuery(event.target.value)} placeholder="搜索模型 ID" ref={searchRef} role="searchbox" value={query} />
            </label>}
          {props.catalogState === "loading" && <div className="provider-onboarding-notice is-visible"><LoaderCircle aria-hidden="true" className="is-spinning" size={16} /><div><strong>正在读取模型目录</strong><span>当前选择保持不变。</span></div></div>}
          {props.catalogState === "unsupported" && <div className="provider-onboarding-notice is-visible is-warning"><ListX aria-hidden="true" size={16} /><div><strong>供应商未提供模型列表</strong><span>可切换到“自定义模型”输入真实模型 ID。</span></div></div>}
          {props.catalogState === "error" && <div className="provider-onboarding-notice is-visible is-danger" role="alert"><CircleAlert aria-hidden="true" size={16} /><div><strong>模型目录读取失败</strong><span>{props.catalogError || "请检查网络或系统代理，当前选择已保留。"}</span><button className="provider-onboarding-refresh" onClick={() => void props.onRefresh()} type="button"><RefreshCw aria-hidden="true" size={13} />重新读取</button></div></div>}
        </div>
        {tab === "discovered" ? <div className="client-model-list">
            {props.catalogState === "idle" ? (
              <div className="client-model-state"><strong>尚未读取模型目录</strong><p>可重新读取或切换到自定义模型。</p><button className="button-secondary" onClick={() => void props.onRefresh()} type="button">读取模型</button></div>
            ) : props.catalogState !== "success" && candidates.length === 0 ? (
              <div className="client-model-state"><strong>{props.catalogState === "loading" ? "正在读取模型" : "暂无发现模型"}</strong></div>
            ) : visible.length === 0 ? (
              <div className="client-model-state"><strong>无匹配项</strong><p>已选择的模型不会被清除。</p></div>
            ) : visible.map((model) => {
              const checked = draft.has(model.id);
              const currentlyMissing = !props.discovered.some((item) => item.id === model.id);
              return (
                <label className={`client-model-row client-model-row--${currentlyMissing ? "pending" : "ready"}`} key={model.id}>
                  <input aria-label={`${model.id} ${checked ? "已接入" : "未接入"}`} checked={checked} onChange={() => toggle(model.id)} type="checkbox" />
                  <span className="client-model-row__copy"><strong title={model.id}>{model.id}</strong><small>{model.source === "manual" ? "手工添加" : currentlyMissing ? "此前发现，当前目录未发现" : "供应商模型目录"}</small></span>
                  <span className="client-model-row__state"><strong>{model.source === "manual" ? "手工添加" : currentlyMissing ? "当前未发现" : "已发现"}</strong><small>{checked ? "已接入" : "未接入"}</small></span>
                </label>
              );
            })}
          </div> : <div className="provider-onboarding-manual-panel">
            <div className="provider-manual-editor">
              <p>模型列表不可用或缺少目标模型时，在这里连续添加自定义模型 ID。</p>
              <div className="provider-manual-input">
                <label className="form-field"><span>自定义模型 ID</span><input aria-label="自定义模型 ID" onChange={(event) => setManualInput(event.target.value)} onKeyDown={(event) => { if (event.key === "Enter") { event.preventDefault(); addManual(); } }} placeholder="例如 qwen3-max" ref={manualInputRef} value={manualInput} /></label>
                <button className="button-secondary" onClick={addManual} type="button"><Plus aria-hidden="true" size={17} />添加</button>
              </div>
              <div aria-live="polite" className="provider-manual-feedback" role="status">{manualFeedback}</div>
            </div>
            <div className="client-model-list">
              {manual.map((model) => <div className="provider-manual-row" key={model.id}><div><strong title={model.id}>{model.id}</strong><small>手工添加 · {draft.has(model.id) ? "已接入" : "未接入"}</small></div><button aria-label={`删除自定义模型 ${model.id}`} className="client-drawer-icon" onClick={() => removeManual(model.id)} title={`删除自定义模型 ${model.id}`} type="button"><Trash2 aria-hidden="true" size={17} /></button></div>)}
            </div>
          </div>}
        <footer className="client-model-drawer__actions">
          <button className="button-secondary" onClick={requestClose} type="button">取消</button>
          <button className="button-primary" onClick={apply} type="button"><Check aria-hidden="true" size={17} />应用选择</button>
        </footer>
      </aside>
      {discardOpen && <DiscardChangesDialog onCancel={cancelDiscard} onConfirm={finishClose} />}
    </div>,
    host,
  );
}
