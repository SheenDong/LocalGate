import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { commands } from "../../lib/commands";
import type { OverviewSnapshot, RequestEventSummary, RequestLifecycleEvent } from "../../lib/contracts";
import {
  buildQuickStats,
  buildRequestRows,
  buildServiceStatus,
  routerStatus,
  routerStatusLabel,
  statusTone,
} from "./quickConsoleData";

type LoadPhase = "loading" | "ready" | "error";
type BusyAction = "stop" | null;

export interface QuickConsoleSource {
  refresh(): Promise<{ overview: OverviewSnapshot; events: RequestEventSummary[] }>;
}

export const tauriQuickConsoleSource: QuickConsoleSource = {
  async refresh() {
    const [overview, events] = await Promise.all([
      commands.getOverview(),
      commands.listRequestEvents(),
    ]);
    return { overview, events };
  },
};

export function QuickConsolePage({ source = tauriQuickConsoleSource }: { source?: QuickConsoleSource } = {}) {
  const [phase, setPhase] = useState<LoadPhase>("loading");
  const [errorMessage, setErrorMessage] = useState<string>("");
  const [overview, setOverview] = useState<OverviewSnapshot | null>(null);
  const [events, setEvents] = useState<RequestEventSummary[]>([]);
  const [busy, setBusy] = useState<BusyAction>(null);
  const [sourceKey] = useState(source);

  const refresh = useCallback(async () => {
    const data = await sourceKey.refresh();
    setOverview(data.overview);
    setEvents(data.events);
  }, [sourceKey]);

  useEffect(() => {
    let cancelled = false;
    let unlistenRequest: UnlistenFn | undefined;
    let unlistenRouter: UnlistenFn | undefined;
    let unlistenFocus: UnlistenFn | undefined;

    const load = async () => {
      try {
        const data = await sourceKey.refresh();
        if (cancelled) return;
        setOverview(data.overview);
        setEvents(data.events);
        setPhase("ready");
        setErrorMessage("");
      } catch {
        if (cancelled) return;
        setPhase("error");
        setErrorMessage("快捷窗口数据读取失败。");
      }
    };

    void load();

    void (async () => {
      try {
        unlistenRequest = await listen<RequestLifecycleEvent>("localgate://request-lifecycle", ({ payload }) => {
          if (payload.phase === "request_finished" || payload.phase === "request_failed") {
            void refresh().catch(() => undefined);
          }
        });
        unlistenRouter = await listen<{ status: "running" | "stopped" | "failed" }>(
          "localgate://router-status",
          ({ payload }) => {
            setOverview((current) => current
              ? { ...current, routerRunning: payload.status === "running", routerStatus: payload.status }
              : current);
          },
        );
        unlistenFocus = await listen("tauri://focus", () => {
          void refresh().catch(() => undefined);
        });
      } catch {
        // 事件不可用时保留初始快照，避免伪装成数据加载失败。
      }
    })();

    return () => {
      cancelled = true;
      unlistenRequest?.();
      unlistenRouter?.();
      unlistenFocus?.();
    };
  }, [sourceKey, refresh]);

  const status = routerStatus(overview);
  const stats = buildQuickStats(events);
  const services = buildServiceStatus(overview);
  const requests = buildRequestRows(events);

  async function stopRouter() {
    setBusy("stop");
    try {
      await commands.setRouterRunning(false);
      await refresh();
    } catch {
      setErrorMessage("Router 停止失败，请重试。");
    } finally {
      setBusy(null);
    }
  }

  return (
    <main className="quick-console" aria-label="LocalGate 快捷窗口">
      <header className="quick-header">
        <div className="quick-brand">
          <span className="quick-brand-mark" aria-hidden="true">LG</span>
          <span>
            <strong>LocalGate</strong>
            <span className={`quick-status quick-status-${statusTone[status]}`}>
              <i aria-hidden="true" />
              {routerStatusLabel[status]}
            </span>
          </span>
        </div>
        <span className="quick-addresses" title={`${services[0].address} · ${services[1].address}`}>
          {services[0].address} · {services[1].address}
        </span>
      </header>

      {phase === "error" ? (
        <section className="quick-error" aria-live="polite">
          <p>{errorMessage}</p>
          <button className="quick-button quick-button-secondary" type="button" onClick={() => window.location.reload()}>重试</button>
        </section>
      ) : (
        <>
          <section className="quick-stats" aria-label="今日统计">
            {stats.map((stat) => (
              <div key={stat.label} className="quick-stat">
                <strong>{phase === "loading" ? "--" : stat.value}</strong>
                <span>{stat.label}</span>
              </div>
            ))}
          </section>

          <section className="quick-section" aria-label="服务状态">
            <h2>服务状态</h2>
            <ul>
              {services.map((service) => (
                <li key={service.protocol} className="quick-service">
                  <span className={`quick-protocol quick-protocol-${service.protocol}`}>{service.protocol}</span>
                  <span className="quick-service-copy">
                    <strong>{service.label}</strong>
                    <span>{service.address}</span>
                  </span>
                  <span className={`quick-item-status quick-item-status-${service.status}`}>{service.statusLabel}</span>
                </li>
              ))}
            </ul>
          </section>

          <section className="quick-section quick-recent" aria-label="最近请求">
            <div className="quick-section-head">
              <h2>最近请求</h2>
              <button className="quick-link" type="button" onClick={() => void commands.openConsole("requests")}>查看全部</button>
            </div>
            {phase === "ready" && requests.length === 0 ? (
              <p className="quick-empty">暂无请求记录</p>
            ) : (
              <ul>
                {requests.map((request) => (
                  <li key={request.id} className="quick-request">
                    <div className="quick-request-top">
                      <span className={`quick-protocol quick-protocol-${request.protocol}`}>{request.protocol}</span>
                      <strong>{request.model}</strong>
                      <span className={`quick-item-status quick-item-status-${request.outcome === "success" ? "normal" : "failed"}`}>
                        {request.outcomeLabel}
                      </span>
                    </div>
                    <div className="quick-request-bottom">
                      <span>{request.chain}</span>
                      <span>{request.latency}</span>
                    </div>
                    {request.failureReason ? (
                      <p title={request.failureReason}>{request.failureReason}</p>
                    ) : null}
                  </li>
                ))}
              </ul>
            )}
          </section>

          <footer className="quick-actions">
            <button className="quick-button quick-button-primary" type="button" onClick={() => void commands.openConsole("overview")}>
              打开控制台
            </button>
            <button
              className="quick-button quick-button-secondary"
              type="button"
              disabled={busy !== null}
              onClick={() => void stopRouter()}
            >
              停止 Router
            </button>
            <button className="quick-button quick-button-secondary" type="button" onClick={() => void commands.exitApp()}>
              退出
            </button>
          </footer>
        </>
      )}
    </main>
  );
}
