import { Component, useEffect, useState, type ErrorInfo, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { primaryNavigation, type NavigationId } from "./navigation";
import { AppShell } from "./AppShell";
import { ProviderList } from "../features/providers/ProviderList";
import { OverviewPage } from "../features/overview/OverviewPage";
import { RequestsPage } from "../features/requests/RequestsPage";
import { UsagePage } from "../features/usage/UsagePage";
import { ClientAccessPage } from "../features/client-access/ClientAccessPage";
import { SettingsPage } from "../features/settings/SettingsPage";
import { useProviderCatalog } from "../features/providers/useProviderCatalog";
import { useBalanceCatalog } from "../features/balance/useBalanceCatalog";
import { commands } from "../lib/commands";
import type { OverviewSnapshot } from "../lib/contracts";

class AppErrorBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state: { error: Error | null } = { error: null };
  static getDerivedStateFromError(error: Error) { return { error }; }
  componentDidCatch(error: Error, info: ErrorInfo) { console.error("LocalGate renderer error", error, info.componentStack); }
  render() {
    if (this.state.error) return <div className="app-error-state"><p className="eyebrow">渲染错误</p><h1>页面加载失败</h1><p>请求记录数据格式异常，已阻止黑屏。请重新打开应用。</p><code>{this.state.error.message}</code></div>;
    return this.props.children;
  }
}

function PlaceholderPage({ id }: { id: NavigationId }) {
  const item = primaryNavigation.find((candidate) => candidate.id === id)!;
  const Icon = item.icon;

  return (
    <div className="placeholder-page">
      <span className="placeholder-icon"><Icon aria-hidden="true" size={22} /></span>
      <p className="eyebrow">暂无数据</p>
      <h1>{item.label}</h1>
      <p>暂无可显示的真实数据。</p>
    </div>
  );
}

export function App() {
  const [activePage, setActivePage] = useState<NavigationId>("overview");
  const [overview, setOverview] = useState<OverviewSnapshot | null>(null);
  const providerCatalog = useProviderCatalog();
  const balanceCatalog = useBalanceCatalog();
  useEffect(() => {
    commands.getOverview().then(setOverview).catch(() => undefined);
  }, []);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;

    void listen<"overview" | "requests">("localgate://console-navigation", ({ payload }) => {
      if (!cancelled) setActivePage(payload);
    }).then((stop) => {
      if (cancelled) stop();
      else unlisten = stop;
    }).catch(() => undefined);

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  function syncRouterRunning(routerRunning: boolean) {
    setOverview((current) => current ? { ...current, routerRunning } : current);
  }

  const navigationItem = primaryNavigation.find((item) => item.id === activePage)!;
  const page = activePage === "overview"
    ? <OverviewPage overview={overview} providers={providerCatalog.providers} />
    : activePage === "providers"
      ? <ProviderList balances={balanceCatalog} catalog={providerCatalog} />
      : activePage === "clients"
        ? <ClientAccessPage />
        : activePage === "requests"
          ? <RequestsPage />
          : activePage === "usage"
            ? <UsagePage balances={balanceCatalog} providers={providerCatalog.providers} />
            : activePage === "settings"
              ? <SettingsPage onRouterRunningChange={syncRouterRunning} />
              : <PlaceholderPage id={activePage} />;

  return (
    <AppShell
      activePage={activePage}
      layout={navigationItem.layout}
      onNavigate={setActivePage}
      routerRunning={overview?.routerRunning ?? false}
    >
      <AppErrorBoundary>{page}</AppErrorBoundary>
    </AppShell>
  );
}
