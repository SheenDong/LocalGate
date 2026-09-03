import { fireEvent, render, screen } from "@testing-library/react";
import mainCapability from "../../src-tauri/capabilities/main.json";
import tauriConfig from "../../src-tauri/tauri.conf.json";
import { AppShell } from "./AppShell";
import { primaryNavigation } from "./navigation";
import "../styles/tokens.css";
import "../styles/global.css";

describe("shared application shell", () => {
  it("owns navigation, dragging, scrolling, and overlays", () => {
    const onNavigate = vi.fn();
    const { container } = render(
      <AppShell
        activePage="overview"
        layout="scene"
        onNavigate={onNavigate}
        routerRunning
      >
        <div>页面内容</div>
      </AppShell>,
    );

    expect(container.querySelector(".window-drag-bar")).toHaveAttribute("data-tauri-drag-region");
    expect(container.querySelector(".main-content")).toHaveClass("main-content--scene");
    expect(container.querySelectorAll("#app-overlay-host")).toHaveLength(1);
    expect(screen.getByRole("button", { name: "运行总览" })).toHaveAttribute("aria-current", "page");
    expect(screen.getByText("运行总览", { selector: ".nav-label" })).toBeInTheDocument();
    expect(screen.getByRole("status", { name: "Router 运行状态：Running" })).toBeInTheDocument();
    expect(screen.getByText("Running", { selector: ".brand-status__label" })).toBeInTheDocument();
    expect(container.querySelector(".dock-status")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "路由策略" })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "供应商" }));
    expect(onNavigate).toHaveBeenCalledWith("providers");
  });

  it("assigns every route to a shared page layout", () => {
    expect(primaryNavigation.map(({ id, layout }) => [id, layout])).toEqual([
      ["overview", "scene"],
      ["providers", "fluid"],
      ["clients", "form"],
      ["requests", "fluid"],
      ["usage", "fluid"],
      ["settings", "form"],
    ]);
  });

  it("keeps the approved minimum window and dedicated drag-row contracts", () => {
    const windowConfig = tauriConfig.app.windows[0];
    const dragHeight = getComputedStyle(document.documentElement)
      .getPropertyValue("--lg-shell-drag-height")
      .trim();

    expect(windowConfig).toMatchObject({
      width: 1280,
      height: 800,
      minWidth: 1000,
      minHeight: 600,
    });
    const overlayTitlebarSafeHeight = getComputedStyle(document.documentElement)
      .getPropertyValue("--lg-shell-overlay-titlebar-safe-height")
      .trim();

    expect(dragHeight).toBe("32px");
    expect(overlayTitlebarSafeHeight).toBe("56px");
    expect(mainCapability.permissions).toContain("core:window:allow-start-dragging");
    expect(mainCapability.permissions).toContain("core:window:allow-internal-toggle-maximize");
  });

  it("feels native while preserving selection in editable content", () => {
    const { container } = render(
      <AppShell
        activePage="overview"
        layout="scene"
        onNavigate={vi.fn()}
        routerRunning
      >
        <input aria-label="可编辑内容" />
        <code className="is-text-selectable">可复制内容</code>
      </AppShell>,
    );

    expect(getComputedStyle(container.querySelector(".app-shell")!).userSelect).toBe("none");
    expect(getComputedStyle(screen.getByRole("textbox", { name: "可编辑内容" })).userSelect).toBe("text");
    expect(getComputedStyle(screen.getByText("可复制内容")).userSelect).toBe("text");
  });

  it("exposes the stopped Router state in the brand area", () => {
    render(
      <AppShell
        activePage="overview"
        layout="scene"
        onNavigate={vi.fn()}
        routerRunning={false}
      >
        <div>页面内容</div>
      </AppShell>,
    );

    expect(screen.getByRole("status", { name: "Router 运行状态：Stopped" })).toBeInTheDocument();
    expect(screen.getByText("Stopped", { selector: ".brand-status__label" })).toBeInTheDocument();
  });

  it("keeps the shared shell size tokens", () => {
    const { container } = render(
      <AppShell
        activePage="overview"
        layout="scene"
        onNavigate={vi.fn()}
        routerRunning
      >
        <div>页面内容</div>
      </AppShell>,
    );
    const rootStyle = getComputedStyle(container.ownerDocument.documentElement);

    expect(rootStyle.getPropertyValue("--lg-shell-dock-expanded").trim()).toBe("216px");
    expect(rootStyle.getPropertyValue("--lg-shell-dock-collapsed").trim()).toBe("88px");
    expect(rootStyle.getPropertyValue("--lg-page-header-height").trim()).toBe("72px");
  });
});
