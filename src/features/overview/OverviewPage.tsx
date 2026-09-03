import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ChevronDown, Globe2, Monitor, SquareTerminal } from "lucide-react";
import { commands } from "../../lib/commands";
import type { ClientView, OverviewSnapshot, Protocol, ProviderSummary, RequestEventSummary } from "../../lib/contracts";
import { ProviderLogo } from "../providers/ProviderLogo";
import codexLogo from "../../../docs/design/assets/codex.png";
import opencodeLogo from "../../../docs/design/assets/opencode.png";
import claudeLogo from "../../../docs/design/assets/claude.png";
import { RequestFlightLayer } from "./RequestFlightLayer";
import { useRequestLifecycle, type RequestFlightState } from "./requestLifecycle";
import { GatewayHud } from "./GatewayHud";
import { buildHistoricalGatewayHudMetrics } from "./latencyHud";
import { RollingNumber } from "./RollingNumber";
import type { TopologyAnchorElements } from "./topologyGeometry";
import { OverviewAnalytics } from "./OverviewAnalyticsPanel";
import { buildRequestQuality, eventsInGatewayHudRange, eventsInRange, type GatewayHudRange } from "./overviewAnalytics";
import { PageHeader } from "../../components/PageHeader";
import { clientPresentation } from "../client-access/ClientFocusCard";

type ProtocolTone = "openai" | "anthropic";

interface OverviewPageProps {
  overview: OverviewSnapshot | null;
  providers: ProviderSummary[];
}

interface TopologyClient {
  id: string;
  name: string;
  protocol: ProtocolTone;
  installed: boolean;
  logo: string;
}

const gatewayHudRanges = [
  { value: "12h", label: "Last 12 Hours" },
  { value: "24h", label: "Last 24 Hours" },
  { value: "3d", label: "Last 3 Days" },
  { value: "7d", label: "Last 7 Days" },
  { value: "30d", label: "Last 1 Month" },
  { value: "all", label: "ALL IN" },
] as const satisfies ReadonlyArray<{ value: GatewayHudRange; label: string }>;

const fallbackClients: TopologyClient[] = [
  { id: "codex", name: "Codex", protocol: "openai", installed: false, logo: codexLogo },
  { id: "claude", name: "Claude CLI", protocol: "anthropic", installed: false, logo: claudeLogo },
  { id: "claude_desktop", name: "Claude Desktop", protocol: "anthropic", installed: false, logo: claudeLogo },
  { id: "opencode", name: "OpenCode", protocol: "openai", installed: false, logo: opencodeLogo },
];

const normalizeProtocol = (value?: string): ProtocolTone => value?.toLowerCase().includes("anthropic") ? "anthropic" : "openai";
const clientId = (name: string) => {
  const value = name.toLowerCase();
  return value.includes("claude desktop")
    ? "claude_desktop"
    : value.includes("claude")
      ? "claude"
      : value.includes("opencode")
        ? "opencode"
        : value.includes("codex")
          ? "codex"
          : value.replace(/[^a-z0-9]+/g, "-");
};
const formatLatency = (milliseconds?: number) => {
  if (milliseconds == null) return { value: "--" };
  return milliseconds < 1000
    ? { value: String(Math.round(milliseconds)), unit: "ms" as const, directionValue: milliseconds }
    : { value: (milliseconds / 1000).toFixed(2), unit: "s" as const, directionValue: milliseconds };
};
function normalizeClients(clients: ClientView[]): TopologyClient[] {
  if (clients.length === 0) return fallbackClients;
  const normalized = clients.map((client) => ({
    id: client.id || clientId(client.name),
    name: client.name,
    protocol: normalizeProtocol(client.protocol),
    installed: client.installed,
    logo: fallbackClients.find((fallback) => fallback.id === (client.id || clientId(client.name)))?.logo ?? codexLogo,
  }));
  return normalized;
}

function protocolEnabled(provider: ProviderSummary, protocol: Protocol) {
  return provider.enabled && provider.endpoints.some((endpoint) => endpoint.enabled && endpoint.protocol === protocol);
}

function connectionCopy(connection: "connecting" | "live" | "disconnected", active: number) {
  if (connection === "connecting") return "连接实时事件";
  if (connection === "disconnected") return "实时事件连接中断";
  return active > 0 ? "实时事件" : "等待请求";
}

function prioritizedProviders(
  providers: ProviderSummary[],
  recentProviderIds: string[],
) {
  const byId = new Map(providers.map((provider) => [provider.id, provider]));
  const recent = [...new Set(recentProviderIds)].flatMap((id) => {
    const provider = byId.get(id);
    return provider ? [provider] : [];
  });
  const recentSet = new Set(recent.map((provider) => provider.id));
  return [
    ...recent,
    ...providers.filter((provider) => provider.enabled && !recentSet.has(provider.id)),
  ].slice(0, 4);
}

export function OverviewPage({ overview, providers }: OverviewPageProps) {
  const [clients, setClients] = useState<TopologyClient[]>(fallbackClients);
  const [requests, setRequests] = useState<RequestEventSummary[]>([]);
  const [gatewayRange, setGatewayRange] = useState<GatewayHudRange>("24h");
  const [requestsLoading, setRequestsLoading] = useState(true);
  const [requestsError, setRequestsError] = useState("");
  const lifecycle = useRequestLifecycle();
  const rawActiveFlights = Object.values(lifecycle.active);
  const rawExitingFlights = Object.values(lifecycle.exiting);
  const channelAvailable = lifecycle.connection !== "disconnected";
  const activeFlights = channelAvailable ? rawActiveFlights : [];
  const visualFlights = channelAvailable ? [...rawActiveFlights, ...rawExitingFlights] : [];
  const recentProviderIds = useMemo(() => {
    const ids: string[] = [];
    for (const flight of [...rawActiveFlights, ...rawExitingFlights]) {
      if (flight.providerId) ids.push(flight.providerId);
    }
    for (const record of requests) {
      if (record.providerId) ids.push(record.providerId);
    }
    return [...new Set(ids)].slice(0, 4);
  }, [rawActiveFlights, rawExitingFlights, requests]);
  const displayedProviders = useMemo(
    () => prioritizedProviders(providers, recentProviderIds),
    [providers, recentProviderIds],
  );
  const displayedClients = useMemo(
    () => clients.slice(0, 4),
    [clients],
  );

  const topologyRef = useRef<HTMLDivElement>(null);
  const clientRefs = useRef(new Map<string, HTMLElement>());
  const providerRefs = useRef(new Map<string, HTMLElement>());
  const openaiRef = useRef<HTMLSpanElement>(null);
  const anthropicRef = useRef<HTMLSpanElement>(null);
  const egressRef = useRef<HTMLSpanElement>(null);

  const getAnchors = useCallback((): TopologyAnchorElements => ({
    container: topologyRef.current,
    clients: clientRefs.current,
    protocols: {
      openai: openaiRef.current,
      anthropic: anthropicRef.current,
    },
    egress: egressRef.current,
    providers: providerRefs.current,
  }), []);

  useEffect(() => {
    let mounted = true;
    commands.listClients()
      .then((records) => { if (mounted) setClients(normalizeClients(records)); })
      .catch(() => undefined);
    return () => { mounted = false; };
  }, []);

  const loadRequests = useCallback(async () => {
    setRequestsLoading(true);
    try {
      const records = await commands.listRequestEvents();
      setRequests(records.filter((record) => record?.requestId));
      setRequestsError("");
    } catch (reason) {
      setRequestsError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setRequestsLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadRequests();
  }, [lifecycle.historyRevision, loadRequests]);

  const activeClientFlights = new Map(
    activeFlights.flatMap((flight) => flight.client ? [[clientId(flight.client), flight] as const] : []),
  );
  const activeProviderFlights = new Map(
    activeFlights.flatMap((flight) => flight.providerId ? [[flight.providerId, flight] as const] : []),
  );
  const knownProviderIds = new Set(providers.map((provider) => provider.id));
  const unknownProvider = visualFlights.some(
    (flight) => flight.providerId && !knownProviderIds.has(flight.providerId),
  );
  const latestFailure = rawExitingFlights
    .filter((flight) => flight.phase === "request_failed")
    .sort((a, b) => b.sequence - a.sequence)[0];
  const topologyError = latestFailure?.failureReason ?? (unknownProvider ? "当前供应商节点不可用" : undefined);
  const todayRequests = eventsInRange(requests, "today");
  const todayQuality = buildRequestQuality(requests, "today");
  const ttft = todayQuality.ttftP50 ?? undefined;
  const gatewayRangeEvents = useMemo(
    () => eventsInGatewayHudRange(requests, gatewayRange),
    [gatewayRange, requests],
  );
  const latencyHud = buildHistoricalGatewayHudMetrics(gatewayRangeEvents);
  const formattedTtft = formatLatency(ttft);
  const successRate = todayQuality.failureRate == null ? "--" : ((todayQuality.successCount / todayQuality.requestCount) * 100).toFixed(1);
  const liveRequestCount = activeFlights.length;
  const liveState = connectionCopy(lifecycle.connection, liveRequestCount);

  return (
    <div className="runtime-overview">
      <PageHeader className="runtime-overview__header" title="运行总览" />

      <section className="overview-scene" aria-labelledby="topology-heading">
        <span className="overview-scene-orbit overview-scene-orbit--outer" />
        <div className="overview-scene__title">
          <span>当前状态</span>
          <h2 id="topology-heading">
            {liveRequestCount > 0 ? (
              <span className="overview-scene__live-count">
                <RollingNumber
                  value={String(liveRequestCount)}
                  ariaLabel={`${liveRequestCount} 个请求正在处理`}
                  integerSlots={1}
                />
                <span className="overview-scene__live-count-copy" aria-hidden="true">个请求正在处理</span>
              </span>
            ) : "当前空闲"}
          </h2>
        </div>
        <div className={`overview-scene__state${lifecycle.connection === "live" && liveRequestCount > 0 ? " is-live" : ""}`}><i />{liveState}</div>

        <div className="overview-topology" ref={topologyRef}>
          <div className="overview-node-column overview-node-column--clients">
            {displayedClients.map((client) => {
              const activeFlight = activeClientFlights.get(client.id);
              const tone = activeFlight?.protocol ?? client.protocol;
              const active = activeFlight !== undefined;
              return (
                <div
                  className={`overview-node${active ? ` is-active is-${tone}` : ""}${client.installed || active ? "" : " is-unavailable"}`}
                  data-testid={`client-${client.id}`}
                  key={client.id}
                  ref={(node) => {
                    if (node) clientRefs.current.set(client.name, node);
                    else clientRefs.current.delete(client.name);
                  }}
                >
                  <span className="overview-node-icon">
                    <img src={client.logo} alt="" />
                    {clientPresentation(client.id).overlay === "terminal" && (
                      <span aria-hidden="true" className="client-logo-overlay client-logo-overlay--terminal">
                        <SquareTerminal size={9} strokeWidth={2.2} />
                      </span>
                    )}
                    {clientPresentation(client.id).overlay === "desktop" && (
                      <span aria-hidden="true" className="client-logo-overlay client-logo-overlay--desktop">
                        <Monitor size={9} strokeWidth={2.2} />
                      </span>
                    )}
                  </span>
                  <div><strong>{client.name}</strong><small>{active ? `${tone === "anthropic" ? "Anthropic" : "OpenAI"} 请求中` : client.installed ? "空闲" : "未发现配置"}</small></div>
                </div>
              );
            })}
          </div>

          <div className="overview-gateway-zone" role="group" aria-label="LocalGate 网关">
            <span className="overview-gateway-circle overview-gateway-circle--lime" aria-hidden="true" />
            <span className="overview-gateway-circle overview-gateway-circle--soft" aria-hidden="true" />
            <div className="overview-gateway-core">
              <div className="overview-gateway-core__head">
                <h3 className="overview-gateway-core__title">LocalGate</h3>
                <label className="overview-gateway-range">
                  <select
                    aria-label="时间范围"
                    className="overview-gateway-range__select"
                    onChange={(event) => setGatewayRange(event.target.value as GatewayHudRange)}
                    value={gatewayRange}
                  >
                    {gatewayHudRanges.map((item) => (
                      <option key={item.value} value={item.value}>{item.label}</option>
                    ))}
                  </select>
                  <ChevronDown aria-hidden="true" size={12} />
                </label>
              </div>
              <GatewayHud ingress={latencyHud.ingress} upstream={latencyHud.upstream} />
              <span aria-label="OpenAI 协议入口" className="overview-gateway-channel overview-gateway-channel--openai" ref={openaiRef}>O</span>
              <span aria-label="Anthropic 协议入口" className="overview-gateway-channel overview-gateway-channel--anthropic" ref={anthropicRef}>A</span>
              <span className="overview-gateway-egress" ref={egressRef} aria-hidden="true" />
            </div>
          </div>

          <div className="overview-node-column overview-node-column--providers">
            {displayedProviders.length > 0 ? displayedProviders.map((provider) => {
              const activeFlight = activeProviderFlights.get(provider.id);
              const tone = activeFlight?.protocol;
              const protocolCopy = [protocolEnabled(provider, "OpenAi") && "OpenAI", protocolEnabled(provider, "Anthropic") && "Anthropic"].filter(Boolean).join(" + ");
              const idleCopy = provider.models[0]?.id ?? protocolCopy ?? "已启用";
              return (
                <div
                  className={`overview-node${tone ? ` is-active is-${tone}` : ""}`}
                  data-testid={`provider-${provider.id}`}
                  key={provider.id}
                  ref={(node) => {
                    if (node) providerRefs.current.set(provider.id, node);
                    else providerRefs.current.delete(provider.id);
                  }}
                >
                  <ProviderLogo provider={provider} size="overview" />
                  <div><strong>{provider.name}</strong><small>{activeFlight ? `${activeFlight.model ?? idleCopy} · 运行中` : idleCopy}</small></div>
                </div>
              );
            }) : (
              <div className="overview-node is-unavailable">
                <span className="overview-provider-placeholder" aria-hidden="true"><Globe2 size={22} /></span>
                <div><strong>未配置供应商</strong><small>添加供应商后显示</small></div>
              </div>
            )}
          </div>
          {topologyError && <span className="overview-topology__error" role="status">{topologyError}</span>}
          <RequestFlightLayer flights={visualFlights} getAnchors={getAnchors} />
        </div>

        <section className="overview-stats overview-stats--instrument" aria-label="今日运行统计">
          <article>
            <span>今日请求</span>
            <strong className="overview-stat__value">
              <RollingNumber
                value={String(todayRequests.length)}
                ariaLabel={`今日请求 ${todayRequests.length}`}
                integerSlots={1}
              />
            </strong>
          </article>
          <article>
            <span>首字延迟 P50</span>
            <strong className="overview-stat__value">
              <RollingNumber
                value={formattedTtft.value}
                ariaLabel={formattedTtft.unit
                  ? `首字延迟 P50 ${formattedTtft.value} ${formattedTtft.unit === "ms" ? "毫秒" : "秒"}`
                  : "首字延迟 P50 暂无数据"}
                integerSlots={1}
                directionValue={formattedTtft.directionValue}
              />
              {formattedTtft.unit && <span className="overview-stat__suffix" aria-hidden="true">{formattedTtft.unit}</span>}
            </strong>
          </article>
          <article>
            <span>请求成功率</span>
            <strong className="overview-stat__value">
              <RollingNumber
                value={successRate}
                ariaLabel={successRate === "--" ? "请求成功率 暂无数据" : `请求成功率 ${successRate}%`}
                integerSlots={1}
              />
              {successRate !== "--" && <span className="overview-stat__suffix" aria-hidden="true">%</span>}
            </strong>
          </article>
        </section>
      </section>

      <OverviewAnalytics events={requests} error={requestsError} loading={requestsLoading} onRetry={() => void loadRequests()} />
    </div>
  );
}
