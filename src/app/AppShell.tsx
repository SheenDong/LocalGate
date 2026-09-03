import type { ReactNode } from "react";
import localgateLogo from "../../design/logo/localgate-preview-v2.svg";
import { primaryNavigation, visibleNavigation, type NavigationId, type PageLayoutMode } from "./navigation";

interface AppShellProps {
  activePage: NavigationId;
  children: ReactNode;
  layout: PageLayoutMode;
  onNavigate: (page: NavigationId) => void;
  routerRunning: boolean;
}

function NavigationButton({ activePage, id, onNavigate }: Pick<AppShellProps, "activePage" | "onNavigate"> & { id: NavigationId }) {
  const item = primaryNavigation.find((candidate) => candidate.id === id)!;
  const Icon = item.icon;
  const active = activePage === item.id;

  return (
    <button
      aria-current={active ? "page" : undefined}
      aria-label={item.label}
      className={`nav-item${active ? " is-active" : ""}`}
      onClick={() => onNavigate(item.id)}
      title={item.label}
      type="button"
    >
      <span className="nav-icon"><Icon aria-hidden="true" size={20} /></span>
      <span className="nav-label">{item.label}</span>
    </button>
  );
}

export function AppShell({ activePage, children, layout, onNavigate, routerRunning }: AppShellProps) {
  const mainItems = visibleNavigation.filter((item) => item.id !== "settings");
  const statusLabel = routerRunning ? "Running" : "Stopped";
  const statusAriaLabel = `Router 运行状态：${statusLabel}`;

  return (
    <div className="app-shell">
      <aside className="sidebar sidebar--dock">
        <div className="brand">
          <img className="brand-mark" src={localgateLogo} alt="LocalGate" />
          <div className="brand-copy">
            <strong className="brand-name">LocalGate</strong>
            <span
              aria-label={statusAriaLabel}
              className={`brand-status${routerRunning ? " is-running" : " is-stopped"}`}
              role="status"
            >
              <i aria-hidden="true" />
              <span className="brand-status__label">{statusLabel}</span>
            </span>
          </div>
        </div>

        <nav className="navigation" aria-label="主导航">
          {mainItems.map((item) => (
            <NavigationButton activePage={activePage} id={item.id} key={item.id} onNavigate={onNavigate} />
          ))}
        </nav>

        <div className="sidebar-bottom">
          <NavigationButton activePage={activePage} id="settings" onNavigate={onNavigate} />
        </div>
      </aside>

      <section className="page-viewport">
        <div aria-hidden="true" className="window-drag-bar" data-tauri-drag-region />
        <main className={`main-content main-content--${layout}`}>{children}</main>
      </section>

      <div className="overlay-host" id="app-overlay-host" />
    </div>
  );
}
