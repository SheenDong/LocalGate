import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { ArrowDown, ArrowUp, ChevronLeft, ChevronRight, RefreshCw } from "lucide-react";
import { commands } from "../../lib/commands";
import type { RequestEventSummary, RequestFilterOptions, RequestLogPage, RequestLogQuery } from "../../lib/contracts";
import { RequestFilterSelect, type RequestFilterOption } from "./RequestFilterSelect";
import { PageHeader } from "../../components/PageHeader";

type NullableNumber = number | null | undefined;
type FilterStatus = "loading" | "ready" | "error";

const emptyFilterOptions: RequestFilterOptions = { clients: [], providers: [], models: [] };

const value = (number: NullableNumber) => number == null ? "--" : number.toLocaleString();
const duration = (number: NullableNumber) => number == null ? "--" : number < 1000 ? `${number} ms` : `${(number / 1000).toFixed(1)} s`;

function latencyTone(number: NullableNumber, kind: "ttft" | "total") {
  if (number == null) return "var(--color-text-faint)";
  if (kind === "ttft") {
    if (number < 1500) return "var(--color-health-good)";
    if (number <= 4000) return "var(--color-health-warn)";
    return "var(--color-health-bad)";
  }
  if (number < 8000) return "var(--color-health-good)";
  if (number <= 30000) return "var(--color-health-warn)";
  return "var(--color-health-bad)";
}

function formatStartedAt(startedAt: string | null | undefined) {
  if (!startedAt) return "--";
  const timestamp = Number(startedAt);
  if (!Number.isFinite(timestamp) || timestamp <= 0) return "--";
  return new Date(timestamp * 1000).toLocaleTimeString([], {
    hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false,
  });
}

function protocolLabel(protocol: string | null | undefined) {
  if (protocol === "openai") return "OpenAI";
  if (protocol === "anthropic") return "Anthropic";
  return protocol || "未知协议";
}

function statusResult(statusCode: NullableNumber) {
  if (statusCode == null) return { className: "request-result--unknown", text: "未知 --" };
  if (statusCode < 400) return { className: "request-result--good", text: `成功 ${statusCode}` };
  if (statusCode < 500) return { className: "request-result--warn", text: `失败 ${statusCode}` };
  return { className: "request-result--bad", text: `失败 ${statusCode}` };
}

function normalizeEvent(raw: RequestEventSummary): RequestEventSummary {
  return {
    ...raw,
    startedAt: raw.startedAt ?? "",
    client: raw.client ?? "未知客户端",
    protocol: raw.protocol ?? "",
    requestPath: raw.requestPath ?? "",
    streaming: raw.streaming ?? false,
    retryCount: raw.retryCount ?? 0,
    failoverChain: Array.isArray(raw.failoverChain) ? raw.failoverChain : [],
    bytes: raw.bytes ?? 0,
  };
}

function modelValue(providerId: string, model: string) {
  return `${encodeURIComponent(providerId)}::${encodeURIComponent(model)}`;
}

function parseModelValue(value: string) {
  const separator = value.indexOf("::");
  if (separator < 0) return null;
  return {
    providerId: decodeURIComponent(value.slice(0, separator)),
    model: decodeURIComponent(value.slice(separator + 2)),
  };
}

function Latency({ event }: { event: RequestEventSummary }) {
  const style = {
    "--request-ttft-color": latencyTone(event.firstTokenLatencyMs, "ttft"),
    "--request-total-color": latencyTone(event.totalLatencyMs, "total"),
  } as CSSProperties;
  return <div
    aria-label={`首字 ${duration(event.firstTokenLatencyMs)}，总耗时 ${duration(event.totalLatencyMs)}`}
    className="request-latency"
    style={style}
  >
    <i aria-hidden="true" className="request-latency__rail" />
    <div className="request-latency__values">
      <span>首字</span><strong>{duration(event.firstTokenLatencyMs)}</strong>
      <span>总耗时</span><strong>{duration(event.totalLatencyMs)}</strong>
    </div>
  </div>;
}

export function RequestsPage() {
  const [filters, setFilters] = useState({ client: null as string | null, providerId: null as string | null, model: null as string | null });
  const [pageNumber, setPageNumber] = useState(1);
  const [logPage, setLogPage] = useState<RequestLogPage | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [filterOptions, setFilterOptions] = useState(emptyFilterOptions);
  const [filterStatus, setFilterStatus] = useState<FilterStatus>("loading");
  const [filterError, setFilterError] = useState("");
  const requestVersion = useRef(0);

  const query = useMemo<RequestLogQuery>(() => ({ ...filters, page: pageNumber }), [filters, pageNumber]);

  const loadPage = useCallback(async (nextQuery: RequestLogQuery) => {
    const version = ++requestVersion.current;
    setLoading(true);
    setError("");
    try {
      const result = await commands.queryRequestEvents(nextQuery);
      if (version !== requestVersion.current) return;
      setLogPage({ ...result, items: result.items.filter((item) => Boolean(item?.requestId)).map(normalizeEvent) });
      setPageNumber(result.page);
    } catch (reason) {
      if (version !== requestVersion.current) return;
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      if (version === requestVersion.current) setLoading(false);
    }
  }, []);

  const loadFilterOptions = useCallback(async () => {
    setFilterStatus("loading");
    setFilterError("");
    try {
      setFilterOptions(await commands.listRequestFilterOptions());
      setFilterStatus("ready");
    } catch (reason) {
      setFilterError(reason instanceof Error ? reason.message : String(reason));
      setFilterStatus("error");
    }
  }, []);

  useEffect(() => { void loadFilterOptions(); }, [loadFilterOptions]);
  useEffect(() => { void loadPage(query); }, [loadPage, query]);

  const clientOptions = useMemo<RequestFilterOption[]>(() => [
    { value: "", label: "全部客户端" },
    ...filterOptions.clients.map((client) => ({ value: client, label: client })),
  ], [filterOptions.clients]);
  const providerOptions = useMemo<RequestFilterOption[]>(() => [
    { value: "", label: "全部供应商" },
    ...filterOptions.providers.map((provider) => ({
      value: provider.providerId, label: provider.name, keywords: [provider.providerId],
    })),
  ], [filterOptions.providers]);
  const visibleModels = filters.providerId
    ? filterOptions.models.filter((option) => option.providerId === filters.providerId)
    : filterOptions.models;
  const modelOptions: RequestFilterOption[] = [
    { value: "", label: "全部模型" },
    ...visibleModels.map((option) => ({
      value: modelValue(option.providerId, option.model),
      label: `${option.model} · ${option.providerName}`,
      keywords: [option.model, option.providerName, option.providerId],
    })),
  ];
  const selectedModelValue = filters.providerId && filters.model
    ? modelValue(filters.providerId, filters.model)
    : "";
  const items = logPage?.items ?? [];
  const totalCount = logPage?.totalCount ?? 0;
  const pageSize = logPage?.pageSize ?? 10;
  const currentPage = logPage?.page ?? pageNumber;
  const totalPages = Math.max(1, Math.ceil(totalCount / pageSize));
  const rangeStart = totalCount === 0 ? 0 : (currentPage - 1) * pageSize + 1;
  const rangeEnd = totalCount === 0 ? 0 : Math.min(currentPage * pageSize, totalCount);
  const hasFilters = Boolean(filters.client || filters.providerId || filters.model);

  const updateProvider = (value: string) => {
    const providerId = value || null;
    const modelStillValid = providerId && filters.model && filterOptions.models.some((option) => (
      option.providerId === providerId && option.model === filters.model
    ));
    setFilters((current) => ({ ...current, providerId, model: modelStillValid ? current.model : null }));
    setPageNumber(1);
  };

  const updateModel = (value: string) => {
    const selected = value ? parseModelValue(value) : null;
    setFilters((current) => ({
      ...current,
      providerId: selected?.providerId ?? current.providerId,
      model: selected?.model ?? null,
    }));
    setPageNumber(1);
  };

  const clearFilters = () => {
    setFilters({ client: null, providerId: null, model: null });
    setPageNumber(1);
  };

  return <div className="requests-page">
    <PageHeader
      actions={<button
        aria-label="刷新请求记录"
        className="icon-button"
        disabled={loading}
        onClick={() => void loadPage(query)}
        title="刷新请求记录"
        type="button"
      ><RefreshCw aria-hidden="true" className={loading ? "is-spinning" : ""} size={15} /></button>}
      title="请求记录"
    />

    <section className="request-workbench">
      <div aria-label="请求筛选" className="request-filters" role="group">
        <RequestFilterSelect
          errorMessage={filterError}
          label="客户端"
          onChange={(value) => { setFilters((current) => ({ ...current, client: value || null })); setPageNumber(1); }}
          onRetry={loadFilterOptions}
          options={clientOptions}
          status={filterStatus}
          value={filters.client ?? ""}
        />
        <RequestFilterSelect
          errorMessage={filterError}
          label="供应商"
          onChange={updateProvider}
          onRetry={loadFilterOptions}
          options={providerOptions}
          status={filterStatus}
          value={filters.providerId ?? ""}
        />
        <RequestFilterSelect
          errorMessage={filterError}
          label="模型"
          onChange={updateModel}
          onRetry={loadFilterOptions}
          options={modelOptions}
          status={filterStatus}
          value={selectedModelValue}
        />
      </div>

      {error && <div className="request-load-error" role="alert">
        <span>{error}</span>
        <button aria-label="重试加载请求记录" onClick={() => void loadPage(query)} type="button">重试</button>
      </div>}

      <div aria-label="脱敏请求记录" className="request-table" role="table">
        <div className="request-table__head" role="row">
          <span role="columnheader">时间</span>
          <span role="columnheader">请求</span>
          <span className="request-route-column" role="columnheader">路由</span>
          <span className="request-token-column" role="columnheader">输入 / 输出</span>
          <span className="request-latency-column" role="columnheader">延迟</span>
          <span className="request-result-column" role="columnheader">结果</span>
        </div>
        {items.map((event) => {
          const providerName = event.providerName?.trim() || "未路由";
          const protocol = protocolLabel(event.protocol);
          const result = statusResult(event.statusCode);
          return <div className="request-table__row" key={event.requestId} role="row">
            <div className="request-time" role="cell"><strong>{formatStartedAt(event.startedAt)}</strong></div>
            <div className="request-summary" role="cell">
              <strong>{event.model || "未知模型"}</strong>
              <small>{event.client || "未知客户端"} · {protocol} → {providerName} · {event.streaming ? "流式" : "非流式"}</small>
            </div>
            <div className="request-route-column" role="cell"><strong>{providerName}</strong><small>{protocol}</small></div>
            <div className="request-token-cell" role="cell">
              <strong>
                <span className="request-token-direction request-token-direction--input" aria-label={`输入 ${value(event.inputTokens)}`}>
                  <ArrowDown aria-hidden="true" className="request-token-direction__icon" size={12} strokeWidth={2.5} />
                  {value(event.inputTokens)}
                </span>
                <span className="request-token-direction request-token-direction--output" aria-label={`输出 ${value(event.outputTokens)}`}>
                  <ArrowUp aria-hidden="true" className="request-token-direction__icon" size={12} strokeWidth={2.5} />
                  {value(event.outputTokens)}
                </span>
              </strong>
              <small>缓存读取 {value(event.cacheReadTokens)}</small>
            </div>
            <div className="request-latency-cell" role="cell"><Latency event={event} /></div>
            <div className="request-result" role="cell"><span className={`request-result-tag ${result.className}`}>{result.text}</span></div>
          </div>;
        })}
        {items.length === 0 && !loading && <div className="request-empty">
          <strong>{hasFilters ? "没有匹配的请求" : "暂无请求记录"}</strong>
          {hasFilters && <button onClick={clearFilters} type="button">清除筛选</button>}
        </div>}
        {items.length === 0 && loading && <div className="request-empty"><span>正在加载请求记录</span></div>}
      </div>

      <footer className="request-pagination">
        <span>{totalCount > pageSize ? `${rangeStart}-${rangeEnd} / 共 ${totalCount} 条` : `共 ${totalCount} 条`}</span>
        {totalCount > pageSize && <div className="request-pagination__controls">
          <button aria-label="上一页" disabled={currentPage <= 1 || loading} onClick={() => setPageNumber((page) => Math.max(1, page - 1))} title="上一页" type="button"><ChevronLeft aria-hidden="true" size={16} /></button>
          <span aria-current="page">{currentPage} / {totalPages}</span>
          <button aria-label="下一页" disabled={currentPage >= totalPages || loading} onClick={() => setPageNumber((page) => Math.min(totalPages, page + 1))} title="下一页" type="button"><ChevronRight aria-hidden="true" size={16} /></button>
        </div>}
      </footer>
    </section>
  </div>;
}
