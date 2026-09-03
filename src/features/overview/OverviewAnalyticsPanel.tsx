import { useMemo, useState } from "react";
import type { CSSProperties } from "react";
import type { RequestEventSummary } from "../../lib/contracts";
import { smoothPath } from "./SmoothAreaChart";
import {
  buildDailyHeatmap,
  buildQualityTrend,
  buildRequestQuality,
  buildTokenDistribution,
  buildTokenTrend,
  eventsInRange,
  summarizeTokens,
  type AnalyticsGranularity,
  type AnalyticsRange,
  type AnalyticsView,
  type QualityTrendBucket,
  type TokenMetric,
  type TokenTrendBucket,
  type TokenTotals,
} from "./overviewAnalytics";

export interface OverviewAnalyticsProps {
  events: RequestEventSummary[];
  loading: boolean;
  error: string;
  onRetry: () => void;
  now?: Date;
}

const rangeLabels: Record<AnalyticsRange, string> = { today: "今日", "7d": "7 天", "30d": "30 天" };
const metricLabels: Record<TokenMetric, string> = {
  total: "总 Token",
  input: "输入 Token",
  output: "输出 Token",
  cacheRead: "缓存读取",
};

function formatToken(value: number) {
  return `${Math.round(value).toLocaleString("zh-CN")} Token`;
}

function formatCompactToken(value: number) {
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(value >= 10_000_000 ? 0 : 1)}M`;
  if (value >= 1_000) return `${(value / 1_000).toFixed(value >= 100_000 ? 0 : 1)}K`;
  return Math.round(value).toLocaleString("zh-CN");
}

function formatPercent(value: number | null) {
  return value == null ? "暂无数据" : `${(value * 100).toFixed(1)}%`;
}

function formatMilliseconds(value: number | null) {
  return value == null ? "暂无数据" : `${Math.round(value)} 毫秒`;
}

function EmptyState({ title, description, size = "overview-analytics__empty--panel" }: {
  title: string;
  description: string;
  size?: string;
}) {
  return (
    <div className={`overview-analytics__empty ${size}`}>
      <div className="overview-analytics__empty-card">
        <strong>{title}</strong>
        <span>{description}</span>
      </div>
    </div>
  );
}

function MetricValue({ label, value, tone, percent }: {
  label: string;
  value: string;
  tone?: "input" | "output" | "cache";
  percent?: number;
}) {
  const style = tone && percent != null ? ({
    "--lg-metric-value": `${Math.max(0, Math.min(100, percent))}%`,
    "--lg-metric-tone": `var(--lg-primitive-${tone === "input" ? "cyan-500" : tone === "output" ? "violet-500" : "canvas-200"})`,
  } as CSSProperties) : undefined;

  return (
    <div className="overview-analytics__metric-item">
      <span>{label}</span>
      <strong>{value}</strong>
      {tone ? <i aria-hidden="true" className={`is-${tone}`} style={style} /> : null}
    </div>
  );
}

function TokenSummary({ totals }: { totals: TokenTotals }) {
  const scale = Math.max(1, totals.total);
  return (
    <div className="overview-analytics__summary">
      <div className="overview-analytics__summary-primary">
        <span>总 Token</span>
        <strong>{formatCompactToken(totals.total)}</strong>
      </div>
      <MetricValue label="输入 Token" percent={(totals.input / scale) * 100} tone="input" value={formatCompactToken(totals.input)} />
      <MetricValue label="输出 Token" percent={(totals.output / scale) * 100} tone="output" value={formatCompactToken(totals.output)} />
      <MetricValue label="缓存读取" percent={(totals.cacheRead / scale) * 100} tone="cache" value={formatCompactToken(totals.cacheRead)} />
    </div>
  );
}

function CompositionPanel({ totals }: { totals: TokenTotals }) {
  const inputOutput = totals.input + totals.output;
  const base = Math.max(1, inputOutput);
  return (
    <section aria-label="Token 构成" className="overview-analytics__composition">
      <div className="overview-analytics__section-head">
        <div>
          <h2>用量构成</h2>
        </div>
      </div>
      <div className="overview-analytics__composition-body">
        <div className="overview-analytics__track">
          <div className="overview-analytics__track-label">
            <span>输入 / 输出</span>
            <span>{formatCompactToken(inputOutput)}</span>
          </div>
          <div
            aria-label={`输入 ${formatToken(totals.input)}，输出 ${formatToken(totals.output)}`}
            className="overview-analytics__track-bar overview-analytics__stack-bar"
            role="img"
          >
            {totals.input > 0 ? <i className="is-input" style={{ width: `${(totals.input / base) * 100}%` }} /> : null}
            {totals.output > 0 ? <i className="is-output" style={{ width: `${(totals.output / base) * 100}%` }} /> : null}
          </div>
        </div>
        <div className="overview-analytics__track">
          <div className="overview-analytics__track-label">
            <span>缓存读取</span>
            <span>{formatCompactToken(totals.cacheRead)}</span>
          </div>
          <div aria-label={`缓存读取 ${formatToken(totals.cacheRead)}`} className="overview-analytics__track-bar overview-analytics__cache-track" role="img">
            {totals.cacheRead > 0 ? <i style={{ width: `${Math.max(2, (totals.cacheRead / base) * 100)}%` }} /> : null}
          </div>
        </div>
        <div className="overview-analytics__composition-facts">
          <div><i className="is-input" /><span>输入 Token</span><strong>{formatCompactToken(totals.input)}</strong></div>
          <div><i className="is-output" /><span>输出 Token</span><strong>{formatCompactToken(totals.output)}</strong></div>
          <div><i className="is-cache" /><span>缓存读取</span><strong>{formatCompactToken(totals.cacheRead)}</strong></div>
        </div>
      </div>
    </section>
  );
}

function RankingPanel({ events, range, groupBy, onGroupBy, now }: {
  events: RequestEventSummary[];
  range: AnalyticsRange;
  groupBy: "provider" | "model";
  onGroupBy: (value: "provider" | "model") => void;
  now: Date;
}) {
  const distribution = buildTokenDistribution(eventsInRange(events, range, now), groupBy).slice(0, 6);
  const maxTotal = Math.max(1, ...distribution.map((item) => item.total));

  return (
    <section aria-label="Token 用量排名" className="overview-analytics__ranking">
      <div className="overview-analytics__section-head">
        <div>
          <h2>用量排名</h2>
        </div>
        <div aria-label="排名维度" className="overview-analytics__view-control" role="group">
          <button aria-pressed={groupBy === "provider"} className={groupBy === "provider" ? "is-active" : undefined} onClick={() => onGroupBy("provider")} type="button">供应商</button>
          <button aria-pressed={groupBy === "model"} className={groupBy === "model" ? "is-active" : undefined} onClick={() => onGroupBy("model")} type="button">模型</button>
        </div>
      </div>
      {distribution.length === 0 ? <EmptyState title="当前范围暂无分布数据" description="请求分发到供应商或模型后开始排名" /> : (
        <table className="overview-analytics__rank-table">
          <thead>
            <tr>
              <th scope="col">名称</th>
              <th scope="col">请求</th>
              <th scope="col">输入</th>
              <th scope="col">输出</th>
              <th scope="col">缓存</th>
              <th scope="col">总量</th>
              <th scope="col">占比</th>
            </tr>
          </thead>
          <tbody>
            {distribution.map((item, index) => (
              <tr key={item.label}>
                <td>
                  <div className="overview-analytics__rank-name">
                    <span aria-hidden="true" className="overview-analytics__rank-logo">{index + 1}</span>
                    <div>
                      <strong>{item.label}</strong>
                      <small>{item.detail ?? "未标记"}</small>
                    </div>
                  </div>
                </td>
                <td>{item.totalRequests.toLocaleString("zh-CN")}</td>
                <td>{formatCompactToken(item.input)}</td>
                <td>{formatCompactToken(item.output)}</td>
                <td>{formatCompactToken(item.cacheRead)}</td>
                <td>{formatCompactToken(item.total)}</td>
                <td>
                  <i aria-hidden="true" className="overview-analytics__rank-share" style={{ "--lg-rank-share": `${(item.total / maxTotal) * 100}%` } as CSSProperties} />
                  <span className="sr-only">{formatPercent(item.total / maxTotal)}</span>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  );
}

function TrendChart({ data }: { data: TokenTrendBucket[] }) {
  const [activeIndex, setActiveIndex] = useState<number | null>(null);
  const max = Math.max(1, ...data.map((item) => item.total));
  const axisStep = data.length <= 30 ? 5 : Math.ceil(data.length / 7);
  const points = data.map((item, index) => ({
    x: data.length === 1 ? 500 : (index / (data.length - 1)) * 1000,
    y: 154 - (item.total / max) * 146,
  }));
  const curve = smoothPath(points);
  const area = points.length ? `${curve} L ${points.at(-1)?.x ?? 0} 158 L ${points[0].x} 158 Z` : "";
  const minWidth = data.length > 100 ? 3000 : data.length > 20 ? 980 : 700;

  return (
    <div className="overview-analytics__trend-scroll">
      <div className="overview-analytics__dual-chart" style={{ "--lg-dual-min-width": `${minWidth}px`, "--lg-chart-points": data.length } as CSSProperties}>
        <div className="overview-analytics__dual-stage">
          <div className="overview-analytics__dual-track">
            <div className="overview-analytics__track-y">
              <span>{formatCompactToken(max)}</span>
              <span>{formatCompactToken(max * 0.66)}</span>
              <span>{formatCompactToken(max * 0.33)}</span>
              <span>0</span>
            </div>
            <div aria-hidden="true" className="overview-analytics__track-grid">
              <i /><i /><i /><i />
            </div>
            <svg aria-hidden="true" className="overview-analytics__trend-line" preserveAspectRatio="none" viewBox="0 0 1000 158">
              <defs>
                <linearGradient id="overview-token-usage-fill" x1="0" x2="0" y1="0" y2="1">
                  <stop offset="0%" stopColor="var(--lg-chart-token-fill)" stopOpacity=".24" />
                  <stop offset="100%" stopColor="var(--lg-chart-token-fill)" stopOpacity="0" />
                </linearGradient>
              </defs>
              <path className="overview-analytics__trend-area" d={area} fill="url(#overview-token-usage-fill)" />
              <path className="overview-analytics__trend-curve" d={curve} />
            </svg>
          </div>
          <div className="overview-analytics__dual-track overview-analytics__dual-track--composition">
            <div className="overview-analytics__track-y"><span>输入 / 输出</span></div>
            <div aria-hidden="true" className="overview-analytics__track-grid overview-analytics__track-grid--composition">
              <i /><i />
            </div>
            <div aria-hidden="true" className="overview-analytics__composition-bars">
              {data.map((item) => (
                <div key={item.key}>
                  {item.input > 0 ? <i className="is-input" style={{ height: `${Math.max(2, (item.input / max) * 100)}%` }} /> : null}
                  {item.output > 0 ? <i className="is-output" style={{ height: `${Math.max(2, (item.output / max) * 100)}%` }} /> : null}
                </div>
              ))}
            </div>
          </div>
          <div aria-hidden="true" className="overview-analytics__dual-axis">
            {data.map((item, index) => (
              <span key={item.key}>{data.length <= 8 || index === 0 || index === data.length - 1 || index % axisStep === 0 ? item.label : ""}</span>
            ))}
          </div>
          <div className="overview-analytics__trend-interactions">
            {data.map((item, index) => {
              const label = `${item.label}，总 Token ${formatToken(item.total)}，输入 ${formatToken(item.input)}，输出 ${formatToken(item.output)}，缓存读取 ${formatToken(item.cacheRead)}`;
              return (
                <button
                  aria-label={label}
                  className={activeIndex === index ? "is-active" : undefined}
                  key={item.key}
                  onBlur={() => setActiveIndex((current) => current === index ? null : current)}
                  onFocus={() => setActiveIndex(index)}
                  onMouseEnter={() => setActiveIndex(index)}
                  onMouseLeave={() => setActiveIndex((current) => current === index ? null : current)}
                  type="button"
                />
              );
            })}
          </div>
          {activeIndex != null && data[activeIndex] ? (
            <div className="overview-analytics__chart-tooltip" role="tooltip">
              <strong>{data[activeIndex].label}</strong>
              <span>总 Token {formatToken(data[activeIndex].total)}</span>
              <span>输入 {formatToken(data[activeIndex].input)}</span>
              <span>输出 {formatToken(data[activeIndex].output)}</span>
              <span>缓存读取 {formatToken(data[activeIndex].cacheRead)}</span>
            </div>
          ) : null}
        </div>
      </div>
    </div>
  );
}

function TrendView({ events, range, granularity, onGranularity, now }: {
  events: RequestEventSummary[];
  range: AnalyticsRange;
  granularity: AnalyticsGranularity;
  onGranularity: (value: AnalyticsGranularity) => void;
  now: Date;
}) {
  const data = buildTokenTrend(events, range, now, granularity);
  return (
    <div className="overview-analytics__analysis-view">
      <div className="overview-analytics__analysis-head">
        <h4>Token 趋势</h4>
        <div className="overview-analytics__analysis-controls">
          <div className="overview-analytics__legend">
            <span><i className="is-line" />总 Token</span>
            <span><i className="is-input" />输入</span>
            <span><i className="is-output" />输出</span>
          </div>
          <div aria-label="统计粒度" className="overview-analytics__granularity-control" role="group">
            <button aria-pressed={granularity === "hour"} className={granularity === "hour" ? "is-active" : undefined} disabled={range === "30d"} onClick={() => onGranularity("hour")} type="button">每小时</button>
            <button aria-pressed={granularity === "day"} className={granularity === "day" ? "is-active" : undefined} disabled={range === "today"} onClick={() => onGranularity("day")} type="button">每日</button>
          </div>
        </div>
      </div>
      <TrendChart data={data} />
    </div>
  );
}

function DailyHeatmap({ events, range, metric, onMetric, now }: {
  events: RequestEventSummary[];
  range: "7d" | "30d";
  metric: TokenMetric;
  onMetric: (metric: TokenMetric) => void;
  now: Date;
}) {
  const cells = buildDailyHeatmap(events, range, metric, now);
  const firstDay = cells[0]?.dateKey ? new Date(`${cells[0].dateKey}T00:00:00`) : now;
  const offset = range === "30d" ? (firstDay.getDay() + 6) % 7 : 0;

  return (
    <div className="overview-analytics__analysis-view">
      <div className="overview-analytics__analysis-head">
        <h4>每日热力</h4>
        <div aria-label="热力指标" className="overview-analytics__metric-control" role="group">
          {(Object.keys(metricLabels) as TokenMetric[]).map((candidate) => (
            <button aria-pressed={metric === candidate} className={metric === candidate ? "is-active" : undefined} key={candidate} onClick={() => onMetric(candidate)} type="button">{metricLabels[candidate]}</button>
          ))}
        </div>
      </div>
      <div className="overview-analytics__heatmap-scroll">
        <div className="overview-analytics__calendar-wrap">
          <div className="overview-analytics__calendar-weekdays">
            {["周一", "周二", "周三", "周四", "周五", "周六", "周日"].map((day) => <span key={day}>{day}</span>)}
          </div>
          <div aria-label="每日 Token 热力图" className="overview-analytics__calendar-grid" role="grid">
            {Array.from({ length: offset }, (_, index) => <span aria-hidden="true" className="is-empty" key={`empty-${index}`} />)}
            {cells.map((cell) => (
              <button
                aria-label={`${cell.dateKey}，${formatToken(cell.value)}，输入 ${formatToken(cell.input)}，输出 ${formatToken(cell.output)}，缓存读取 ${formatToken(cell.cacheRead)}`}
                className={`overview-analytics__calendar-day level-${cell.level}`}
                key={cell.dateKey}
                role="gridcell"
                type="button"
              >
                <span>{cell.dateKey.slice(5)}</span>
                <strong>{formatCompactToken(cell.value)}</strong>
              </button>
            ))}
          </div>
          <div className="overview-analytics__heat-legend">
            <span>较少</span>
            <i className="level-1" /><i className="level-2" /><i className="level-3" /><i className="level-4" />
            <span>较多</span>
          </div>
        </div>
      </div>
    </div>
  );
}

function QualityGraph({ data }: { data: QualityTrendBucket[] }) {
  const p95Max = Math.max(1, ...data.map((item) => item.ttftP95 ?? 0));
  const points = data.map((item, index) => ({
    x: data.length === 1 ? 500 : (index / (data.length - 1)) * 1000,
    y: 96 - ((item.ttftP50 ?? 0) / p95Max) * 88,
  }));
  const p95Points = data.map((item, index) => ({
    x: data.length === 1 ? 500 : (index / (data.length - 1)) * 1000,
    y: 96 - ((item.ttftP95 ?? 0) / p95Max) * 88,
  }));
  const failureMax = Math.max(1, ...data.map((item) => item.failureCount));

  return (
    <div className="overview-analytics__quality-scroll">
      <div className="overview-analytics__quality-tracks">
        <div className="overview-analytics__quality-track">
          <span className="overview-analytics__quality-track-name">失败</span>
          <div className="overview-analytics__quality-grid"><i /><i /><i /></div>
          <div className="overview-analytics__quality-columns" style={{ "--lg-chart-points": data.length } as CSSProperties}>
            {data.map((item) => (
              <span aria-label={`${item.label}，${item.failureCount} 个失败请求`} className="overview-analytics__quality-column" key={item.key}>
                <i style={{ height: `${(item.failureCount / failureMax) * 88}%` }} />
              </span>
            ))}
          </div>
        </div>
        <div className="overview-analytics__quality-track">
          <span className="overview-analytics__quality-track-name">TTFT</span>
          <div className="overview-analytics__quality-grid"><i /><i /><i /></div>
          <svg aria-hidden="true" className="overview-analytics__quality-line" preserveAspectRatio="none" viewBox="0 0 1000 100">
            <path className="is-p50" d={smoothPath(points)} />
            <path className="is-p95" d={smoothPath(p95Points)} />
          </svg>
        </div>
      </div>
    </div>
  );
}

function RequestQuality({ events, range, now }: { events: RequestEventSummary[]; range: AnalyticsRange; now: Date }) {
  const quality = buildRequestQuality(events, range, now);
  const trend = buildQualityTrend(events, range, now);

  return (
    <div className="overview-analytics__analysis-view">
      <div className="overview-analytics__analysis-head">
        <h4>请求质量</h4>
        <div className="overview-analytics__legend">
          <span><i className="is-failure" />最终失败</span>
          <span><i className="is-line" />P50</span>
          <span><i className="is-p95" />P95</span>
        </div>
      </div>
      <div className="overview-analytics__quality-summary">
        <MetricValue label="请求" value={quality.requestCount.toLocaleString("zh-CN")} />
        <MetricValue label="失败请求" value={String(quality.failureCount)} />
        <MetricValue label="失败率" value={formatPercent(quality.failureRate)} />
        <MetricValue label="TTFT P50" value={formatMilliseconds(quality.ttftP50)} />
        <MetricValue label="TTFT P95" value={formatMilliseconds(quality.ttftP95)} />
      </div>
      <QualityGraph data={trend} />
      <p className="overview-analytics__quality-note">首字延迟统计：{quality.ttftObservedCount}/{quality.requestCount} 条请求有有效数据。</p>
    </div>
  );
}

export function OverviewAnalytics({ events, loading, error, onRetry, now = new Date() }: OverviewAnalyticsProps) {
  const [view, setView] = useState<AnalyticsView>("token");
  const [range, setRange] = useState<AnalyticsRange>("today");
  const [metric, setMetric] = useState<TokenMetric>("total");
  const [granularity, setGranularity] = useState<AnalyticsGranularity>("hour");
  const [groupBy, setGroupBy] = useState<"provider" | "model">("provider");
  const scopedEvents = useMemo(() => eventsInRange(events, range, now), [events, now, range]);
  const totals = useMemo(() => summarizeTokens(scopedEvents), [scopedEvents]);

  function selectView(nextView: AnalyticsView) {
    setView(nextView);
    if (nextView === "heatmap" && range === "today") setRange("7d");
  }

  function selectRange(nextRange: AnalyticsRange) {
    setRange(nextRange);
    setGranularity(nextRange === "today" ? "hour" : "day");
  }

  return (
    <section aria-label="运行分析" className="overview-analytics">
      <header className="overview-analytics__header">
        <div>
          <h2>Token 用量</h2>
        </div>
        <div aria-label="时间范围" className="overview-analytics__range-control" role="group">
          {(view === "heatmap" ? ["7d", "30d"] as const : ["today", "7d", "30d"] as const).map((candidate) => (
            <button aria-pressed={range === candidate} className={range === candidate ? "is-active" : undefined} key={candidate} onClick={() => selectRange(candidate)} type="button">{rangeLabels[candidate]}</button>
          ))}
        </div>
      </header>
      <div aria-busy={loading} className="overview-analytics__body">
        {loading && events.length === 0 ? (
          <div aria-label="正在加载运行分析" className="overview-analytics__skeleton">
            <i /><i /><i />
          </div>
        ) : error && events.length === 0 ? (
          <div className="overview-analytics__state overview-analytics__state--error" role="alert">
            <strong>{error}</strong>
            <button onClick={onRetry} type="button">重新加载分析数据</button>
          </div>
        ) : (
          <>
            {error ? <div className="overview-analytics__status-note overview-analytics__status-note--error" role="status"><span>部分数据 · {error}</span></div> : null}
            {scopedEvents.length === 0 ? (
              <EmptyState size="overview-analytics__empty--page" title="当前范围暂无 Token 记录" description="请求通过 LocalGate 后，这里会显示用量、构成、排名和趋势" />
            ) : (
              <>
                <TokenSummary totals={totals} />
                <div className="overview-analytics__content-grid">
                  <CompositionPanel totals={totals} />
                  <RankingPanel events={events} groupBy={groupBy} now={now} onGroupBy={setGroupBy} range={range} />
                </div>
                <section className="overview-analytics__analysis-shell">
                  <div className="overview-analytics__analysis-bar">
                    <h3>运行分析</h3>
                    <div aria-label="运行分析视图" className="overview-analytics__analysis-tabs" role="tablist">
                      <button aria-selected={view === "token"} className={view === "token" ? "is-active" : undefined} id="overview-analytics-tab-token" onClick={() => selectView("token")} role="tab" type="button">Token 趋势</button>
                      <button aria-selected={view === "heatmap"} className={view === "heatmap" ? "is-active" : undefined} id="overview-analytics-tab-heatmap" onClick={() => selectView("heatmap")} role="tab" type="button">每日热力</button>
                      <button aria-selected={view === "quality"} className={view === "quality" ? "is-active" : undefined} id="overview-analytics-tab-quality" onClick={() => selectView("quality")} role="tab" type="button">请求质量</button>
                    </div>
                  </div>
                  {view === "token" ? <TrendView events={events} granularity={granularity} now={now} onGranularity={setGranularity} range={range} /> : view === "heatmap" ? <DailyHeatmap events={events} metric={metric} now={now} onMetric={setMetric} range={range === "today" ? "7d" : range} /> : <RequestQuality events={events} now={now} range={range} />}
                </section>
              </>
            )}
          </>
        )}
      </div>
    </section>
  );
}
