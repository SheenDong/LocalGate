import { RefreshCw } from "lucide-react";
import type { BalanceCatalog } from "../balance/useBalanceCatalog";
import { formatBalanceAmount } from "../balance/formatBalanceAmount";
import type { BalanceState, ProviderSummary } from "../../lib/contracts";
import { PageHeader } from "../../components/PageHeader";
import { ProviderLogo } from "../providers/ProviderLogo";

export interface UsagePageProps {
  providers: ProviderSummary[];
  balances: BalanceCatalog;
}

function statusText(state: BalanceState | undefined) {
  if (!state) return "余额尚未配置";
  if (state.status === "success") return "已更新";
  if (state.status === "failed") return "查询失败";
  if (state.status === "querying") return "正在查询";
  if (state.status === "pending") return "尚未查询";
  if (state.status === "disabled") return "余额查询已关闭";
  return "余额尚未配置";
}

export function UsagePage({ providers, balances }: UsagePageProps) {
  const totals = providers.reduce<Record<string, number>>((grouped, provider) => {
    const state = balances.states[provider.id];
    if (state?.status !== "success" || !state.unit || state.amount === null) return grouped;
    const amount = Number(state.amount);
    if (!Number.isFinite(amount)) return grouped;
    grouped[state.unit] = (grouped[state.unit] ?? 0) + amount;
    return grouped;
  }, {});
  const totalEntries = Object.entries(totals).sort(([left], [right]) => left.localeCompare(right));
  const configuredProviders = providers.filter((provider) => {
    const state = balances.states[provider.id];
    return state && state.status !== "unconfigured";
  });
  const successfulProviders = configuredProviders.filter((provider) => balances.states[provider.id]?.status === "success");

  function refreshAll() {
    void Promise.allSettled(configuredProviders
      .filter((provider) => balances.states[provider.id]?.status !== "disabled")
      .map((provider) => balances.query(provider.id)));
  }

  return (
    <div className="usage-page">
      <PageHeader actions={<button aria-label="刷新全部余额" className="icon-button" onClick={refreshAll} title="刷新全部余额" type="button"><RefreshCw aria-hidden="true" size={15} /></button>} title="用量与余额" />
      {balances.error && <p className="form-error" role="alert">{balances.error}</p>}
      <section className="usage-total">
        <div className="usage-total__main">
          <span>已配置供应商总余额</span>
          <div className="usage-total__groups">{totalEntries.length > 0 ? totalEntries.map(([unit, amount]) => <strong key={unit}>{unit} {formatBalanceAmount(amount)}</strong>) : <strong>暂无可用余额</strong>}</div>
          <small>{providers.length ? `另有 ${totalEntries.length > 1 ? "多币种" : ""} · 不跨币种合并` : "尚未配置供应商"}</small>
        </div>
        <div className="usage-total__facts">
          <div className="usage-total__fact"><strong>{successfulProviders.length} / {configuredProviders.length}</strong><span>已获取余额</span></div>
          <div className="usage-total__fact"><strong>{String(totalEntries.length)}</strong><span>币种分组</span></div>
        </div>
      </section>
      {providers.length === 0 ? <div className="empty-state"><h2>暂无供应商余额</h2><p>添加供应商并启用余额查询后，这里会显示当前结果。</p></div> : (
        <section className="balance-rows">
          <div className="balance-rows__head">
            <div><h2>供应商余额</h2></div>
            <span>最近更新 {new Date().toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" })}</span>
          </div>
          <div className="balance-list">
            {providers.map((provider) => {
              const balance = balances.states[provider.id];
              const amount = balance?.status === "success" && balance.amount !== null ? `${balance.unit ?? ""} ${formatBalanceAmount(balance.amount)}`.trim() : "--";
              const statusLabel = balance?.status === "success" ? "已更新" : balance?.status === "failed" ? "查询失败" : balance?.status === "querying" ? "正在查询" : balance?.status === "disabled" ? "已关闭" : "未配置";
              const statusClass = balance?.status === "success" ? "is-success" : "";
              return (
                <article className="balance-row" key={provider.id}>
                  <ProviderLogo provider={provider} size="overview" />
                  <div><strong>{provider.name}</strong><small>{balance?.error ?? statusText(balance)}</small></div>
                  <span className={`tag ${statusClass}`}>{statusLabel}</span>
                  <div className={`balance-row__value is-${balance?.status === "success" ? "good" : balance?.status === "failed" ? "warn" : "neutral"}`}><strong>{amount}</strong><small>当前余额</small></div>
                </article>
              );
            })}
          </div>
        </section>
      )}
    </div>
  );
}
