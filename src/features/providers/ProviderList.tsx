import { useEffect, useMemo, useState } from "react";
import { Plus, RefreshCw, Search, X } from "lucide-react";
import { ProviderActionsMenu } from "./ProviderActionsMenu";
import { ProviderDeleteDialog } from "./ProviderDeleteDialog";
import { ProviderEditor } from "./ProviderEditor";
import { ProviderLogo } from "./ProviderLogo";
import type { ProviderCatalog } from "./useProviderCatalog";
import type { BalanceCatalog } from "../balance/useBalanceCatalog";
import { formatBalanceAmount } from "../balance/formatBalanceAmount";
import { formatBalanceUpdatedAt, formatBalanceUpdatedAtTitle } from "../balance/formatBalanceUpdatedAt";
import { commands } from "../../lib/commands";
import type { ProviderSummary, Protocol } from "../../lib/contracts";
import { PageHeader } from "../../components/PageHeader";

export interface ProviderListProps {
  catalog: ProviderCatalog;
  balances?: BalanceCatalog;
}

const protocolDisplayOrder: Record<Protocol, number> = {
  OpenAi: 0,
  Anthropic: 1,
};

function enabledProtocols(provider: ProviderSummary): Protocol[] {
  return [...new Set(provider.endpoints.filter((endpoint) => endpoint.enabled).map((endpoint) => endpoint.protocol))]
    .sort((left, right) => protocolDisplayOrder[left] - protocolDisplayOrder[right]);
}

function providerStatus(provider: ProviderSummary) {
  if (!provider.enabled) return { className: "", label: "已停用" };
  if (provider.missingCapabilities.length > 0) return { className: " is-warning", label: "需要补充验证" };
  return { className: " is-enabled", label: "已启用 · 已验证" };
}

export function ProviderList({ balances, catalog }: ProviderListProps) {
  const [showEditor, setShowEditor] = useState(false);
  const [editingProvider, setEditingProvider] = useState<ProviderSummary | null>(null);
  const [searchOpen, setSearchOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [providerToDelete, setProviderToDelete] = useState<ProviderSummary | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [deleteError, setDeleteError] = useState("");
  const [balanceTimeNow, setBalanceTimeNow] = useState(() => Date.now());
  const enabledCount = catalog.providers.filter((provider) => provider.enabled).length;
  const filteredProviders = useMemo(() => {
    const normalized = query.trim().toLocaleLowerCase();
    return normalized
      ? catalog.providers.filter((provider) => provider.name.toLocaleLowerCase().includes(normalized))
      : catalog.providers;
  }, [catalog.providers, query]);

  useEffect(() => {
    const timer = window.setInterval(() => setBalanceTimeNow(Date.now()), 60_000);
    return () => window.clearInterval(timer);
  }, []);

  function closeEditor() {
    setShowEditor(false);
    setEditingProvider(null);
  }

  if (showEditor || editingProvider) {
    return (
      <ProviderEditor
        provider={editingProvider ?? undefined}
        onReadApiKey={commands.readProviderApiKey}
        onReadBalanceConfig={commands.getBalanceConfig}
        onCancel={closeEditor}
        onDiscover={(protocol, baseUrl, fullUrl, useSystemProxy, apiKey, providerId) => commands.discoverProviderModels(protocol, baseUrl, fullUrl, useSystemProxy, apiKey, providerId)}
        onInspect={commands.inspectProviderEndpoint}
        onValidateBalance={commands.validateBalanceConfig}
        onSaved={async (request) => {
          const provider = editingProvider
            ? await commands.updateProvider(editingProvider.id, request)
            : await commands.createProvider(request);
          catalog.setProviders((current) => editingProvider
            ? current.map((item) => item.id === provider.id ? provider : item)
            : [provider, ...current]);
          closeEditor();
        }}
      />
    );
  }

  function requestDelete(provider: ProviderSummary) {
    setDeleteError("");
    setProviderToDelete(provider);
  }

  async function confirmDelete() {
    if (!providerToDelete || deleting) return;
    const provider = providerToDelete;
    setDeleting(true);
    setDeleteError("");
    try {
      await commands.deleteProvider(provider.id);
      catalog.setProviders((current) => current.filter((item) => item.id !== provider.id));
      setProviderToDelete(null);
    } catch (reason) {
      setDeleteError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setDeleting(false);
    }
  }

  return (
    <div className="provider-list-page">
      <PageHeader
        actions={<div className="provider-header-actions">
          {searchOpen ? (
            <label className="provider-search">
              <Search aria-hidden="true" size={18} />
              <input aria-label="搜索供应商" autoFocus onChange={(event) => setQuery(event.target.value)} placeholder="搜索供应商" value={query} />
              <button aria-label="关闭搜索" onClick={() => { setQuery(""); setSearchOpen(false); }} title="关闭搜索" type="button"><X aria-hidden="true" size={16} /></button>
            </label>
          ) : (
            <button aria-label="搜索供应商" className="icon-button" onClick={() => setSearchOpen(true)} title="搜索供应商" type="button"><Search aria-hidden="true" size={18} /></button>
          )}
          <button className="button-primary" onClick={() => setShowEditor(true)} type="button"><Plus aria-hidden="true" size={17} />添加供应商</button>
        </div>}
        className="provider-list-header"
        title="供应商"
      />

      <section aria-label="供应商列表" className="provider-stage">
        <div className="provider-stage__intro">
          <div><h2>已连接的服务</h2></div>
          <span className="provider-stage__count">{String(enabledCount).padStart(2, "0")} / ONLINE</span>
        </div>
        {catalog.error && <p className="provider-stage__error" role="alert">{catalog.error}</p>}
        {catalog.loading && catalog.providers.length === 0 ? (
          <div className="provider-stage__empty" aria-busy="true"><h3>正在读取供应商</h3><p>本地配置加载完成后会显示在这里。</p></div>
        ) : filteredProviders.length === 0 ? (
          <div className="provider-stage__empty"><h3>{catalog.providers.length === 0 ? "还没有供应商" : "没有匹配的供应商"}</h3><p>{catalog.providers.length === 0 ? "使用右上角的添加操作连接第一个模型服务。" : "调整搜索内容后重试。"}</p></div>
        ) : (
          <div className="provider-object-list">
            {filteredProviders.map((provider) => {
              const balance = balances?.states[provider.id];
              const balanceAmount = balance?.status === "success" && balance.amount
                ? `${balance.unit ?? ""} ${formatBalanceAmount(balance.amount)}`.trim()
                : "--";
              const balanceLabel = balance?.status === "success" ? formatBalanceUpdatedAt(balance.queriedAt, balanceTimeNow)
                : balance?.status === "failed" ? "查询失败"
                  : balance?.status === "querying" ? "正在查询"
                    : balance?.status === "pending" ? "尚未查询"
                    : balance?.status === "disabled" ? "余额查询已关闭"
                      : "余额尚未配置";
              const canQueryBalance = Boolean(balance && balance.status !== "disabled" && balance.status !== "unconfigured");
              return <article className="provider-object" key={provider.id}>
                <div className="provider-object__identity">
                  <ProviderLogo provider={provider} size="list" />
                  <div><strong>{provider.name}</strong><span className={`provider-object__status${providerStatus(provider).className}`}><i />{providerStatus(provider).label}</span></div>
                </div>
                <div aria-label={`${provider.name} 已配置协议`} className="provider-object__protocols">
                  {enabledProtocols(provider).map((protocol) => (
                    <span className="provider-object__protocol" key={protocol} title={protocol === "OpenAi" ? "OpenAI Compatible" : "Anthropic Compatible"}>
                      <i className={`provider-protocol-mark provider-protocol-mark--${protocol === "OpenAi" ? "openai" : "anthropic"}`}>{protocol === "OpenAi" ? "O" : "A"}</i>
                      {protocol === "OpenAi" ? "OpenAI" : "Anthropic"}
                    </span>
                  ))}
                </div>
                <div className="provider-object__balance">
                  <div><strong>{balanceAmount}</strong><span title={balance?.status === "success" ? formatBalanceUpdatedAtTitle(balance.queriedAt) : undefined}>{balanceLabel}</span></div>
                  <button aria-label={`刷新 ${provider.name} 余额`} className="provider-object__balance-refresh" disabled={!canQueryBalance || balance?.status === "querying"} onClick={() => { if (canQueryBalance) void balances?.query(provider.id); }} title={canQueryBalance ? `刷新 ${provider.name} 余额` : "请先启用余额查询"} type="button"><RefreshCw aria-hidden="true" className={balance?.status === "querying" ? "is-spinning" : undefined} size={15} /></button>
                </div>
                <ProviderActionsMenu provider={provider} onDelete={() => requestDelete(provider)} onEdit={() => setEditingProvider(provider)} onSupplementalValidation={() => setEditingProvider(provider)} />
              </article>
            })}
          </div>
        )}
      </section>
      {providerToDelete && (
        <ProviderDeleteDialog
          deleting={deleting}
          error={deleteError}
          onCancel={() => { setDeleteError(""); setProviderToDelete(null); }}
          onConfirm={() => void confirmDelete()}
          providerName={providerToDelete.name}
        />
      )}
    </div>
  );
}
