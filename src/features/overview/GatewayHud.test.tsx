import { render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { GatewayHud } from "./GatewayHud";
import type { LatencyHudMetric } from "./latencyHud";
import globalCss from "../../styles/global.css?raw";
import tokenCss from "../../styles/tokens.css?raw";

const ingress: LatencyHudMetric = {
  value: 2.4,
  display: "2.4",
  unit: "ms",
  fillRatio: 0.12,
};

const upstream: LatencyHudMetric = {
  value: 30_000,
  display: "30.0",
  unit: "s",
  fillRatio: 0.5,
};

let animateMock: ReturnType<typeof vi.fn>;

function setReducedMotion(matches: boolean) {
  vi.stubGlobal("matchMedia", vi.fn().mockReturnValue({
    matches,
    media: "(prefers-reduced-motion: reduce)",
    onchange: null,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    addListener: vi.fn(),
    removeListener: vi.fn(),
    dispatchEvent: vi.fn(),
  }));
}

beforeEach(() => {
  setReducedMotion(false);
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({
    x: 0,
    y: 0,
    width: 16,
    height: 16,
    top: 0,
    right: 16,
    bottom: 16,
    left: 0,
    toJSON: () => ({}),
  } as DOMRect);
  animateMock = vi.fn().mockReturnValue({
    finished: new Promise(() => undefined),
    cancel: vi.fn(),
    commitStyles: vi.fn(),
  } as unknown as Animation);
  Object.defineProperty(HTMLElement.prototype, "animate", {
    configurable: true,
    value: animateMock,
  });
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  delete (HTMLElement.prototype as Partial<HTMLElement>).animate;
});

describe("GatewayHud", () => {
  it("renders one primary latency and one quieter secondary latency", () => {
    render(<GatewayHud ingress={ingress} upstream={upstream} />);

    expect(screen.getByLabelText("网关延迟")).toBeInTheDocument();
    expect(screen.getByText("2.4 毫秒")).toHaveClass("rolling-number__accessible");
    expect(screen.getByText("30.0 秒")).toHaveClass("rolling-number__accessible");
    expect(screen.getByText("入口处理").closest("section")).not.toHaveAttribute("aria-labelledby");
    expect(screen.getByText("服务商首响").closest("section")).not.toHaveAttribute("aria-labelledby");
    expect(screen.getByText("ms")).toHaveClass("overview-gateway-hud__unit--secondary");
    expect(screen.getByText("ms")).toHaveAttribute("aria-hidden", "true");
    expect(screen.getByText("s")).toHaveClass("overview-gateway-hud__unit--primary");
    expect(screen.getByText("s")).toHaveAttribute("aria-hidden", "true");
    expect(screen.getByTestId("ingress-fill")).toHaveStyle({ width: "12%", left: "0%" });
    expect(screen.getByTestId("ingress-fill")).not.toHaveStyle({ transform: "scaleX(0.12)" });
    expect(screen.getByTestId("ingress-fill")).toHaveClass("overview-gateway-hud__fill--ingress");
    expect(screen.getByTestId("upstream-fill")).toHaveStyle({ width: "50%", left: "0%" });
    expect(screen.getByTestId("upstream-fill")).not.toHaveStyle({ transform: "scaleX(0.5)" });
    expect(screen.getByTestId("upstream-fill")).toHaveClass("overview-gateway-hud__fill--upstream");
  });

  it("keeps fixed units and empty tracks when no samples exist", () => {
    const missingIngress: LatencyHudMetric = { display: "--", unit: "ms", fillRatio: 0 };
    const missingUpstream: LatencyHudMetric = { display: "--", unit: "s", fillRatio: 0 };

    render(<GatewayHud ingress={missingIngress} upstream={missingUpstream} />);

    expect(screen.getAllByText("暂无数据")).toHaveLength(2);
    expect(screen.getByText("ms")).toBeVisible();
    expect(screen.getByText("s")).toBeVisible();
    expect(screen.getByTestId("ingress-fill")).toHaveStyle({ width: "0%", left: "0%" });
    expect(screen.getByTestId("upstream-fill")).toHaveStyle({ width: "0%", left: "0%" });
  });

  it("shows six equal ingress scale segments", () => {
    render(<GatewayHud ingress={ingress} upstream={upstream} />);

    expect(screen.getByTestId("ingress-fill").parentElement).toHaveClass("overview-gateway-hud__track--ingress");
    expect(document.querySelectorAll(".overview-gateway-hud__segments i")).toHaveLength(5);
    expect(globalCss).toMatch(
      /\.overview-gateway-hud__segments\s*\{[^}]*grid-template-columns:\s*repeat\(6,\s*minmax\(0,\s*1fr\)\)/s,
    );
  });

  it("marks the missing primary value with the unavailable class", () => {
    const missingUpstream: LatencyHudMetric = { display: "--", unit: "s", fillRatio: 0 };

    render(<GatewayHud ingress={ingress} upstream={missingUpstream} />);

    expect(screen.getByText("暂无数据").closest(".overview-gateway-hud__value--primary"))
      .toHaveClass("is-unavailable");
  });

  it("lays out the primary metric as a simple grid row matching the prototype", () => {
    expect(globalCss).toMatch(
      /\.overview-gateway-hud__primary\s*\{[^}]*display:\s*grid[^}]*grid-template-columns:\s*minmax\(0,\s*1fr\)\s+auto/s,
    );
    expect(globalCss).toMatch(
      /\.overview-gateway-hud__value\s*\{[^}]*display:\s*inline-flex[^}]*font-family:\s*var\(--font-rounded\)/s,
    );
  });

  it("restarts only the reduced-motion fade while exposing the latest value immediately", () => {
    setReducedMotion(true);
    const view = render(<GatewayHud ingress={ingress} upstream={upstream} />);
    const previousFill = screen.getByTestId("upstream-fill");

    view.rerender(<GatewayHud
      ingress={{ ...ingress, value: 10, display: "10.0", fillRatio: 0.5 }}
      upstream={{ ...upstream, value: 60_000, display: "60.0", fillRatio: 1 }}
    />);

    expect(screen.getByText("60.0 秒")).toHaveClass("rolling-number__accessible");
    expect(screen.getByTestId("upstream-fill")).not.toBe(previousFill);
    expect(animateMock).not.toHaveBeenCalled();
  });
});
