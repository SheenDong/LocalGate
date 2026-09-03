import { useRef, useState } from "react";
import { CheckCircle2, Eye, EyeOff, LoaderCircle, RotateCcw, WalletCards } from "lucide-react";
import type { BalanceQueryConfig, BalanceTestResult } from "../../lib/contracts";
import { formatBalanceAmount } from "../balance/formatBalanceAmount";
import { BalanceScriptEditor } from "./BalanceScriptEditor";

export const DEFAULT_BALANCE_QUERY_SCRIPT = `({
  request: {
    url: "{{baseUrl}}/user/balance",
    method: "GET",
    headers: { Authorization: "Bearer {{apiKey}}" }
  },
  extractor(response) {
    return {
      isValid: response.status >= 200 && response.status < 300,
      remaining: response.body.balance,
      unit: response.body.currency ?? "USD"
    };
  }
})`;

export function defaultBalanceDraft(providerId: string): BalanceQueryConfig {
  return {
    providerId,
    queryScript: DEFAULT_BALANCE_QUERY_SCRIPT,
    timeoutSeconds: 10,
    enabled: false,
    intervalMinutes: 30,
  };
}

export interface ProviderBalanceEditorProps {
  apiKey: string;
  baseUrl: string;
  draft: BalanceQueryConfig;
  hasApiKey: boolean;
  loading?: boolean;
  onChange: (draft: BalanceQueryConfig) => void;
  onValidate: (draft: BalanceQueryConfig) => Promise<BalanceTestResult>;
  validationContext: string;
}

function validationFingerprint(draft: BalanceQueryConfig, context: string) {
  return JSON.stringify({ ...draft, enabled: false, context });
}

export function ProviderBalanceEditor({ apiKey, baseUrl, draft, hasApiKey, loading = false, onChange, onValidate, validationContext }: ProviderBalanceEditorProps) {
  const [validating, setValidating] = useState(false);
  const [validationResult, setValidationResult] = useState<BalanceTestResult | null>(null);
  const [error, setError] = useState("");
  const [invalidated, setInvalidated] = useState(false);
  const [showApiKey, setShowApiKey] = useState(false);
  const latestDraft = useRef(draft);
  const latestValidationContext = useRef(validationContext);
  latestDraft.current = draft;
  latestValidationContext.current = validationContext;

  function update(patch: Partial<BalanceQueryConfig>) {
    const wasEnabled = draft.enabled;
    onChange({ ...draft, ...patch, enabled: false });
    setValidationResult(null);
    setError("");
    setInvalidated(wasEnabled || invalidated);
  }

  async function activate() {
    if (validating || loading) return;
    setValidating(true);
    setError("");
    setValidationResult(null);
    const candidate = { ...draft, enabled: false };
    const fingerprint = validationFingerprint(candidate, validationContext);
    onChange(candidate);
    try {
      const result = await onValidate(candidate);
      if (validationFingerprint(latestDraft.current, latestValidationContext.current) !== fingerprint) {
        setInvalidated(true);
        return;
      }
      setValidationResult(result);
      setInvalidated(false);
      onChange({ ...latestDraft.current, enabled: true });
    } catch (reason) {
      if (validationFingerprint(latestDraft.current, latestValidationContext.current) !== fingerprint) {
        setInvalidated(true);
        return;
      }
      setError(reason instanceof Error ? reason.message : String(reason));
      onChange({ ...latestDraft.current, enabled: false });
    } finally {
      setValidating(false);
    }
  }

  function deactivate() {
    onChange({ ...draft, enabled: false });
    setValidationResult(null);
    setError("");
    setInvalidated(false);
  }

  return (
    <section aria-busy={validating || undefined} aria-label="余额查询配置" className="provider-balance-card" role="region">
      <header className="provider-balance-card__head">
        <div className="provider-balance-card__title">
          <span aria-hidden="true" className="provider-balance-card__symbol"><WalletCards size={18} /></span>
          <div><h2>余额查询</h2><p>配置余额请求与响应提取逻辑</p></div>
        </div>
        <label className="balance-toggle-label" title={!hasApiKey ? "请先填写 API Key" : validating ? "正在验证余额查询" : draft.enabled ? "关闭余额查询" : "启用并验证余额查询"}>
          <span>启用余额查询</span>
          <input aria-label="启用余额查询" checked={draft.enabled} className="protocol-toggle-input" disabled={!hasApiKey || validating || loading} onChange={(event) => event.target.checked ? void activate() : deactivate()} type="checkbox" />
          <span aria-hidden="true" className="protocol-toggle-track" />
        </label>
      </header>

      <div className="provider-balance-card__content">
        <div aria-label="余额查询支持变量" className="balance-variable-list">
          <div className="balance-variable-row"><code>{"{{baseUrl}}"}</code><span title={baseUrl || undefined}>{baseUrl || "未填写"}</span></div>
          <div className="balance-variable-row">
            <code>{"{{apiKey}}"}</code>
            <span className="balance-variable-secret">
              <span>{showApiKey && apiKey ? apiKey : "••••••••••••"}</span>
              <button aria-label={showApiKey ? "隐藏余额查询 API Key" : "显示余额查询 API Key 明文"} className="balance-variable-secret__toggle" disabled={!apiKey} onClick={() => setShowApiKey((current) => !current)} title={showApiKey ? "隐藏 API Key" : "显示 API Key 明文"} type="button">{showApiKey ? <EyeOff aria-hidden="true" size={15} /> : <Eye aria-hidden="true" size={15} />}</button>
            </span>
          </div>
        </div>

        <div className="provider-balance-timing-grid">
          <label className="form-field"><span>超时时间</span><span className="balance-number-field"><input aria-label="查询超时（秒）" disabled={validating || loading} max="60" min="1" onChange={(event) => update({ timeoutSeconds: Number(event.target.value) })} type="number" value={draft.timeoutSeconds} /><span>秒</span></span></label>
          <label className="form-field"><span>自动查询间隔</span><span className="balance-number-field"><input aria-label="查询间隔（分钟）" disabled={validating || loading} max="1440" min="1" onChange={(event) => update({ intervalMinutes: Number(event.target.value) })} type="number" value={draft.intervalMinutes} /><span>分钟</span></span></label>
        </div>

        <div className="balance-script-heading"><div><h3>查询脚本</h3><span>JavaScript</span></div><button className="button-secondary" disabled={validating || loading} onClick={() => update({ queryScript: DEFAULT_BALANCE_QUERY_SCRIPT })} type="button"><RotateCcw aria-hidden="true" size={14} />恢复默认</button></div>
        <BalanceScriptEditor disabled={validating || loading} onChange={(queryScript) => update({ queryScript })} value={draft.queryScript} />

        <div aria-live="polite" className="balance-validation-state">
          {validating && <><LoaderCircle aria-hidden="true" className="is-spinning" size={14} /><span>正在验证余额查询</span></>}
          {!validating && validationResult && <><CheckCircle2 aria-hidden="true" size={14} /><span>{`查询成功：${formatBalanceAmount(validationResult.amount)} ${validationResult.unit}`}</span></>}
          {!validating && invalidated && !error && <span>配置已修改，需要重新验证</span>}
        </div>
        {error && <p aria-live="polite" className="balance-validation-error" role="alert">{error}</p>}
      </div>
    </section>
  );
}
