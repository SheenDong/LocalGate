import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { OverviewPage } from "./OverviewPage";
import type { ClientView, OverviewSnapshot, ProviderSummary, RequestEventSummary } from "../../lib/contracts";
import type { RequestLifecycleState } from "./requestLifecycle";
import globalCss from "../../styles/global.css?raw";
import tokenCss from "../../styles/tokens.css?raw";

const { listClients, listRequestEvents, mockUseRequestLifecycle } = vi.hoisted(() => ({
  listClients: vi.fn(),
  listRequestEvents: vi.fn(),
  mockUseRequestLifecycle: vi.fn(),
}));

const originalAnimate = HTMLElement.prototype.animate;

vi.mock("../../lib/commands", () => ({
  commands: { listClients, listRequestEvents },
}));

vi.mock("./requestLifecycle", async (importOriginal) => {
  const original = await importOriginal<typeof import("./requestLifecycle")>();
  return { ...original, useRequestLifecycle: mockUseRequestLifecycle };
});

const overview: OverviewSnapshot = {
  routerRunning: true,
  openaiAddr: "127.0.0.1:8317",
  anthropicAddr: "127.0.0.1:8318",
  availableEndpoints: 2,
  totalEndpoints: 2,
};

const providers: ProviderSummary[] = [{
  id: "provider-anyrouter",
  name: "AnyRouter",
  enabled: true,
  hasApiKey: true,
  protocols: ["OpenAi"],
  health: "Unknown",
  models: [],
  validationModels: [],
  endpoints: [{ protocol: "OpenAi", baseUrl: "https://api.example.com/v1", priority: 1, enabled: true }],
  websiteUrl: "",
  baseUrl: "",
  fullUrl: false,
  useSystemProxy: false,
  logoState: "Missing",
  logoVersion: null,
  capabilityValidations: [],
  missingCapabilities: [],
}];

function provider(id: string, name: string): ProviderSummary {
  return { ...providers[0], id, name };
}

function client(id: string, name: string, protocol: string): ClientView {
  return {
    id,
    name,
    installed: true,
    managed: false,
    partial: false,
    path: `/tmp/${id}.json`,
    protocol,
    publishedModelCount: 0,
    mappingModelCount: 0,
    unavailableModelCount: 0,
    configUpdatedAt: null,
  };
}

function lifecycle(overrides: Partial<RequestLifecycleState> = {}): RequestLifecycleState {
  return {
    active: {},
    exiting: {},
    seenByRequest: {},
    cursor: 0,
    snapshotReady: true,
    connection: "live",
    historyRevision: 0,
    latencySamples: [],
    ...overrides,
  };
}

function flight(overrides: Record<string, unknown> = {}) {
  return {
    sequence: 1,
    occurredAt: "1723600000000",
    requestId: "request-1",
    phase: "request_started" as const,
    client: "Codex",
    protocol: "openai" as const,
    model: "gpt-5.6-sol",
    ...overrides,
  };
}

function request(overrides: Partial<RequestEventSummary> = {}): RequestEventSummary {
  return {
    requestId: "request-1",
    startedAt: String(Math.floor(Date.now() / 1000)),
    client: "Codex",
    protocol: "openai",
    requestPath: "/v1/responses",
    streaming: true,
    providerId: "provider-anyrouter",
    providerName: "AnyRouter",
    statusCode: 200,
    retryCount: 0,
    failoverChain: [],
    bytes: 128,
    ...overrides,
  };
}

describe("overview page", () => {
  beforeEach(() => {
    listClients.mockReset().mockResolvedValue([]);
    listRequestEvents.mockReset().mockResolvedValue([]);
    mockUseRequestLifecycle.mockReset().mockReturnValue(lifecycle());
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({
      x: 0,
      y: 0,
      left: 0,
      top: 0,
      width: 100,
      height: 40,
      right: 100,
      bottom: 40,
      toJSON: () => ({}),
    } as DOMRect);
    Object.defineProperty(HTMLElement.prototype, "animate", {
      configurable: true,
      value: vi.fn(() => ({
        commitStyles: vi.fn(),
        cancel: vi.fn(),
        finished: new Promise<void>(() => undefined),
      } as unknown as Animation)),
    });
  });

  afterEach(() => {
    vi.restoreAllMocks();
    vi.useRealTimers();
    Object.defineProperty(HTMLElement.prototype, "animate", {
      configurable: true,
      value: originalAnimate,
    });
  });

  it("renders ingress only for request_started", async () => {
    mockUseRequestLifecycle.mockReturnValue(lifecycle({ active: { r1: flight() } }));
    const { container } = render(<OverviewPage overview={overview} providers={providers} />);

    await waitFor(() => expect(container.querySelector('[data-segment="ingress"]')).toBeInTheDocument());
    expect(container.querySelector('[data-segment="egress"]')).not.toBeInTheDocument();
  });

  it("keeps a single concise page title and mounts the shared analysis workbench", async () => {
    render(<OverviewPage overview={overview} providers={providers} />);

    expect(screen.getByRole("heading", { name: "运行总览", level: 1 })).toBeVisible();
    expect(screen.queryByText(/LocalGate 在线|实时请求流向|模拟实时请求/)).not.toBeInTheDocument();
    expect(await screen.findByRole("region", { name: "运行分析" })).toBeVisible();
    expect(listRequestEvents).toHaveBeenCalledTimes(1);
  });

  it("starts egress at the single LocalGate point after route_selected", async () => {
    mockUseRequestLifecycle.mockReturnValue(lifecycle({
      active: { r1: flight({ phase: "route_selected", sequence: 2, providerId: "provider-anyrouter" }) },
    }));
    const { container } = render(<OverviewPage overview={overview} providers={providers} />);

    await waitFor(() => expect(container.querySelector('[data-segment="egress"]')).toBeInTheDocument());
    expect(container.querySelectorAll(".overview-gateway-egress")).toHaveLength(1);
  });

  it("does not count visual exits as active requests", async () => {
    mockUseRequestLifecycle.mockReturnValue(lifecycle({
      exiting: {
        r1: flight({
          phase: "request_finished",
          providerId: "provider-anyrouter",
          exiting: true,
          holdUntil: Date.now() + 500,
          removeAt: Date.now() + 660,
        }),
      },
    }));
    render(<OverviewPage overview={overview} providers={providers} />);

    expect(screen.getByText("当前空闲")).toBeVisible();
    expect(await screen.findByText("等待请求")).toBeVisible();
  });

  it("rolls the live request count while keeping model identifiers static", () => {
    mockUseRequestLifecycle.mockReturnValue(lifecycle({
      active: {
        r1: flight({ phase: "route_selected", providerId: "provider-anyrouter" }),
      },
    }));
    render(<OverviewPage overview={overview} providers={providers} />);

    const heading = screen.getByRole("heading", { name: "1 个请求正在处理" });
    expect(within(heading).getByText("1 个请求正在处理").closest(".rolling-number"))
      .toHaveAttribute("data-display-value", "1");
    expect(within(heading).getByText("个请求正在处理")).toHaveAttribute("aria-hidden", "true");

    const modelIdentifier = screen.getByText("gpt-5.6-sol · 运行中");
    expect(modelIdentifier.closest(".rolling-number")).not.toBeInTheDocument();
  });

  it("shows the fixed public failure reason while a failed path exits", () => {
    mockUseRequestLifecycle.mockReturnValue(lifecycle({
      exiting: {
        r1: flight({
          sequence: 2,
          phase: "request_failed",
          failureStage: "routing",
          failureReason: "路由选择失败",
          exiting: true,
          holdUntil: Date.now() + 500,
          removeAt: Date.now() + 660,
        }),
      },
    }));
    render(<OverviewPage overview={overview} providers={providers} />);

    expect(screen.getByRole("status")).toHaveTextContent("路由选择失败");
  });

  it("preserves the approved overview composition", () => {
    const { container } = render(<OverviewPage overview={overview} providers={providers} />);
    const gateway = screen.getByRole("group", { name: "LocalGate 网关" });
    const scene = container.querySelector(".overview-scene");

    expect(container.querySelector(".runtime-overview__header")).toBeInTheDocument();
    expect(container.querySelectorAll(".overview-scene-orbit")).toHaveLength(1);
    expect(scene?.querySelector(":scope > .overview-scene-orbit--outer")).toBeInTheDocument();
    expect(scene?.querySelector(":scope > .overview-scene-orbit--inner")).not.toBeInTheDocument();
    expect(gateway.querySelector(":scope > .overview-gateway-circle--lime")).toBeInTheDocument();
    expect(gateway.querySelector(":scope > .overview-gateway-circle--soft")).toBeInTheDocument();
    expect(gateway.querySelector(":scope > .overview-gateway-core")).toBeInTheDocument();
    expect(gateway.querySelectorAll(":scope > .overview-gateway-circle, :scope > .overview-gateway-core")).toHaveLength(3);
    expect(container.querySelector(".overview-node-column--clients")).toBeInTheDocument();
    expect(container.querySelector(".overview-gateway-core")).toBeInTheDocument();
    expect(container.querySelector(".overview-node-column--providers")).toBeInTheDocument();
    expect(container.querySelector(".provider-logo--overview")).toBeInTheDocument();
    expect(container.querySelector(".overview-provider-mark")).not.toBeInTheDocument();
    expect(container.querySelector(".overview-stats--instrument")).toBeInTheDocument();
  });

  it("keeps the LocalGate lane centered without a narrow-window scroll canvas", () => {
    expect(globalCss).not.toMatch(/\.overview-scene\s*\{\s*overflow-x:\s*auto/);
    expect(globalCss).not.toMatch(/\.overview-topology\s*\{\s*min-width:\s*920px/);
    expect(globalCss).toMatch(
      /grid-template-columns:\s*minmax\(152px,\s*\.8fr\)\s+minmax\(330px,\s*1\.5fr\)\s+minmax\(152px,\s*\.8fr\)/,
    );
  });

  it("keeps the outer orbit centered and anchors the three gateway circles to one bottom point", () => {
    expect(tokenCss).toContain("--lg-overview-orbit-outer-min-size: 694px;");
    expect(tokenCss).toContain("--lg-overview-orbit-outer-max-size: 1020px;");
    expect(tokenCss).toContain("--lg-overview-orbit-outer-ratio: 136cqh;");
    expect(globalCss).toMatch(/\.overview-scene\s*\{[^}]*container-type:\s*size/s);
    expect(globalCss).toMatch(/\.overview-scene-orbit\s*\{[^}]*aspect-ratio:\s*1/s);
    expect(globalCss).toMatch(
      /\.overview-scene-orbit--outer\s*\{[^}]*top:\s*50%[^}]*transform:\s*translate\(-50%,\s*-50%\)/s,
    );
    expect(tokenCss).toContain("--lg-overview-circle-junction-bottom: 64px;");
    expect(tokenCss).toContain("--lg-overview-core-soft-size-delta: 36px;");
    expect(globalCss).toMatch(
      /\.overview-gateway-circle,\s*\.overview-gateway-core\s*\{[^}]*left:\s*50%[^}]*bottom:\s*var\(--lg-overview-circle-junction-bottom\)[^}]*transform:\s*translateX\(-50%\)/s,
    );
    expect(globalCss).toMatch(
      /\.overview-gateway-circle--soft\s*\{[^}]*width:\s*170px/s,
    );
    expect(globalCss).not.toMatch(/\.overview-scene-orbit--inner\s*\{/);
    expect(globalCss).not.toMatch(/\.overview-gateway-core\s*\{[^}]*height:\s*clamp/s);
  });

  it("keeps request paths above decorative circles and below topology nodes", () => {
    expect(globalCss).toMatch(/\.overview-gateway-zone\s*\{[^}]*z-index:\s*auto/s);
    expect(globalCss).toMatch(/\.overview-gateway-circle--lime\s*\{[^}]*z-index:\s*0/s);
    expect(globalCss).toMatch(/\.overview-gateway-circle--soft\s*\{[^}]*z-index:\s*1/s);
    expect(globalCss).toMatch(/\.request-flight-layer\s*\{[^}]*z-index:\s*2/s);
    expect(globalCss).toMatch(/\.overview-gateway-core\s*\{[^}]*z-index:\s*3/s);
    expect(globalCss).toMatch(/\.overview-node-column\s*\{[^}]*z-index:\s*3/s);
  });

  it("uses the scene content height to preserve the default bottom whitespace", () => {
    expect(globalCss).not.toContain("min-height: calc(100vh - 52px)");
    expect(globalCss).toMatch(
      /\.main-content--scene\s*\{[^}]*display:\s*flex[^}]*flex-direction:\s*column/s,
    );
    expect(globalCss).toMatch(/\.main-content--scene\s*>\s*\.runtime-overview\s*\{[^}]*flex:\s*1 0 auto/s);
  });

  it("keeps an active provider visible ahead of inactive providers", async () => {
    const extraProviders = ["one", "two", "three"].map((id) => ({
      ...providers[0],
      id: `provider-${id}`,
      name: `Provider ${id}`,
    }));
    mockUseRequestLifecycle.mockReturnValue(lifecycle({
      active: { r1: flight({ phase: "route_selected", providerId: "provider-anyrouter" }) },
    }));
    render(<OverviewPage overview={overview} providers={[...extraProviders, ...providers]} />);

    expect(await screen.findByText("AnyRouter")).toBeVisible();
  });

  it("keeps four client nodes in client onboarding order", async () => {
    listClients.mockResolvedValue([
      client("codex", "Codex", "OpenAI 协议"),
      client("claude", "Claude CLI", "Anthropic 协议"),
      client("claude_desktop", "Claude Desktop", "Anthropic 协议"),
      client("opencode", "OpenCode", "OpenAI 协议"),
    ]);
    listRequestEvents.mockResolvedValue([
      request({ requestId: "newest", client: "Codex" }),
      request({ requestId: "middle", client: "OpenCode" }),
      request({ requestId: "older", client: "Claude Desktop" }),
    ]);
    const { container } = render(<OverviewPage overview={overview} providers={providers} />);

    await waitFor(() => expect(container.querySelector('[data-testid="client-codex"]')).toHaveTextContent("空闲"));
    const nodes = await waitFor(() => {
      const clientNodes = Array.from(
        container.querySelectorAll(".overview-node-column--clients .overview-node"),
      );
      expect(clientNodes).toHaveLength(4);
      return clientNodes;
    });
    expect(nodes.map((node) => node.textContent)).toEqual([
      "Codex空闲",
      "Claude CLI空闲",
      "Claude Desktop空闲",
      "OpenCode空闲",
    ]);
    expect(nodes[1]?.querySelector(".client-logo-overlay--terminal")).toBeInTheDocument();
    expect(nodes[2]?.querySelector(".client-logo-overlay--desktop")).toBeInTheDocument();
    expect(nodes[0]?.querySelector(".client-logo-overlay")).not.toBeInTheDocument();
  });

  it("keeps four provider nodes ordered by recent provider use", async () => {
    listRequestEvents.mockResolvedValue([
      request({ requestId: "newest", providerId: "live", providerName: "Live" }),
      request({ requestId: "middle", providerId: "old", providerName: "Old" }),
      request({ requestId: "older", providerId: "older", providerName: "Older" }),
      request({ requestId: "oldest", providerId: "oldest", providerName: "Oldest" }),
    ]);
    const { container } = render(<OverviewPage overview={overview} providers={[
      provider("unused", "Unused"),
      provider("old", "Old"),
      provider("older", "Older"),
      provider("oldest", "Oldest"),
      provider("live", "Live"),
    ]} />);

    await waitFor(() => expect(container.querySelector('[data-testid="provider-live"]')).toHaveTextContent("Live"));
    const nodes = await waitFor(() => {
      const providerNodes = Array.from(
        container.querySelectorAll(".overview-node-column--providers .overview-node"),
      );
      expect(providerNodes).toHaveLength(4);
      return providerNodes;
    });
    expect(nodes.map((node) => node.getAttribute("data-testid"))).toEqual([
      "provider-live",
      "provider-old",
      "provider-older",
      "provider-oldest",
    ]);
    expect(screen.queryByText("Unused")).not.toBeInTheDocument();
  });

  it("shows disconnected state without rendering request paths", () => {
    mockUseRequestLifecycle.mockReturnValue(lifecycle({
      connection: "disconnected",
      active: { r1: flight() },
    }));
    const { container } = render(<OverviewPage overview={overview} providers={providers} />);

    expect(screen.getByText("实时事件连接中断")).toBeVisible();
    expect(container.querySelector(".request-flight-layer")).not.toBeInTheDocument();
  });

  it("loads clients once and refreshes history only when lifecycle revision changes", async () => {
    const view = render(<OverviewPage overview={overview} providers={providers} />);
    await waitFor(() => {
      expect(listClients).toHaveBeenCalledTimes(1);
      expect(listRequestEvents).toHaveBeenCalledTimes(1);
    });

    mockUseRequestLifecycle.mockReturnValue(lifecycle({ historyRevision: 3 }));
    view.rerender(<OverviewPage overview={overview} providers={providers} />);
    await waitFor(() => expect(listRequestEvents).toHaveBeenCalledTimes(2));
    expect(listClients).toHaveBeenCalledTimes(1);
  });

  it("renders the single-focus latency HUD in the LocalGate core without moving anchors", async () => {
    const nowSeconds = Math.floor(Date.now() / 1000);
    listRequestEvents.mockResolvedValue([
      request({ requestId: "one", ingressLatencyMs: 10, firstTokenLatencyMs: 200, startedAt: String(nowSeconds - 60) }),
      request({ requestId: "two", ingressLatencyMs: 14, firstTokenLatencyMs: 280, startedAt: String(nowSeconds - 120) }),
    ]);
    mockUseRequestLifecycle.mockReturnValue(lifecycle({
      active: { r1: flight() },
    }));
    const { container } = render(<OverviewPage overview={overview} providers={providers} />);

    await screen.findByText("12.0 毫秒");
    const gateway = screen.getByRole("group", { name: "LocalGate 网关" });
    expect(gateway).toBeVisible();
    expect(within(gateway).getByText("O")).toHaveClass("overview-gateway-channel--openai");
    expect(within(gateway).getByText("A")).toHaveClass("overview-gateway-channel--anthropic");
    expect(within(gateway).getByText("LocalGate")).toBeVisible();
    expect(within(gateway).getByText("入口处理")).toBeVisible();
    expect(within(gateway).getByText("服务商首响")).toBeVisible();
    expect(within(gateway).getByText("12.0 毫秒").closest(".rolling-number")).toHaveAttribute("data-display-value", "12.0");
    expect(within(gateway).getByText("0.2 秒").closest(".rolling-number")).toHaveAttribute("data-display-value", "0.2");
    expect(within(gateway).getByText("ms")).toBeVisible();
    expect(within(gateway).getByText("s")).toBeVisible();
    expect(gateway.querySelector(".overview-gateway-hud")).toBeInTheDocument();
    expect(gateway.querySelector(".overview-gateway-hud__primary")).toBeInTheDocument();
    expect(gateway.querySelector(".overview-gateway-hud__secondary")).toBeInTheDocument();
    expect(within(gateway).queryByText(/最近 5 个请求/)).not.toBeInTheDocument();
    expect(within(gateway).queryByText("20 ms")).not.toBeInTheDocument();
    expect(within(gateway).queryByText("60 s")).not.toBeInTheDocument();
    expect(gateway.querySelector("img")).not.toBeInTheDocument();
    expect(gateway.querySelectorAll(".overview-gateway-channel")).toHaveLength(2);
    expect(gateway.querySelectorAll(".overview-gateway-egress")).toHaveLength(1);
    expect(screen.getAllByText("AnyRouter").length).toBeGreaterThan(0);
    expect(screen.getByRole("heading", { name: "1 个请求正在处理" })).toBeVisible();
  });

  it("lets the gateway HUD select a time range and averages historical metrics in that range", async () => {
    const nowSeconds = Math.floor(Date.now() / 1000);
    listRequestEvents.mockResolvedValue([
      request({ requestId: "recent", ingressLatencyMs: 4000, firstTokenLatencyMs: 1000, startedAt: String(nowSeconds - 60) }),
      request({ requestId: "older", ingressLatencyMs: 8000, firstTokenLatencyMs: 3000, startedAt: String(nowSeconds - 36 * 60 * 60) }),
    ]);
    render(<OverviewPage overview={overview} providers={providers} />);

    const range = await screen.findByRole("combobox", { name: "时间范围" });
    expect(range).toHaveValue("24h");
    expect(await screen.findByText("4000.0 毫秒")).toBeVisible();
    expect(screen.getByText("1.0 秒")).toBeVisible();

    fireEvent.change(range, { target: { value: "12h" } });
    expect(screen.getByText("1.0 秒")).toBeVisible();

    fireEvent.change(range, { target: { value: "all" } });
    expect(await screen.findByText("6000.0 毫秒")).toBeVisible();
    expect(screen.getByText("2.0 秒")).toBeVisible();
    expect(screen.getByRole("option", { name: "Last 12 Hours" })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "ALL IN" })).toBeInTheDocument();
  });

  it("shows unavailable historical metrics when the selected event range is empty", async () => {
    mockUseRequestLifecycle.mockReturnValue(lifecycle({
      latencySamples: [
        { requestId: "one", ingressLatencyMs: 10, upstreamLatencyMs: 200 },
      ],
    }));
    render(<OverviewPage overview={overview} providers={providers} />);

    const gateway = screen.getByRole("group", { name: "LocalGate 网关" });
    await waitFor(() => {
      expect(within(gateway).getAllByText("暂无数据")).toHaveLength(2);
    });
    expect(screen.getByText("当前空闲")).toBeVisible();
  });

  it("continues using historical metrics when the event channel disconnects mid-request", async () => {
    const nowSeconds = Math.floor(Date.now() / 1000);
    listRequestEvents.mockResolvedValue([
      request({ requestId: "one", ingressLatencyMs: 10, firstTokenLatencyMs: 200, startedAt: String(nowSeconds - 60) }),
    ]);
    mockUseRequestLifecycle.mockReturnValue(lifecycle({
      connection: "disconnected",
      active: { r1: flight() },
      latencySamples: [
        { requestId: "one", ingressLatencyMs: 99, upstreamLatencyMs: 999 },
      ],
    }));
    render(<OverviewPage overview={overview} providers={providers} />);

    expect(await screen.findByText("10.0 毫秒")).toBeVisible();
    const gateway = screen.getByRole("group", { name: "LocalGate 网关" });
    expect(within(gateway).getByText("0.2 秒").closest(".rolling-number"))
      .toHaveAttribute("data-display-value", "0.2");
  });

  it("places the secondary metric at opposite ends and keeps pill end caps while their fill changes", () => {
    expect(globalCss).toMatch(
      /\.overview-gateway-hud__secondary-head\s*\{[^}]*display:\s*contents/s,
    );
    expect(globalCss).toMatch(
      /\.overview-gateway-hud__fill\s*\{[^}]*border-radius:\s*inherit[^}]*transition:\s*width[^;}]*,\s*left/s,
    );
    expect(globalCss).not.toMatch(/\.overview-gateway-hud__fill\s*\{[^}]*transform:/s);
  });

  it("centers the complete HUD metric stack vertically inside the core", () => {

    expect(globalCss).toMatch(
      /\.overview-gateway-hud\s*\{[^}]*display:\s*grid[^}]*gap:\s*13px/s,
    );
    expect(globalCss).not.toMatch(/\.overview-gateway-hud__secondary\s*\{[^}]*top:/s);
    expect(globalCss).not.toMatch(/\.overview-gateway-hud__primary\s*\{[^}]*top:/s);
  });

  it("derives trustworthy statistics from request records", async () => {
    listRequestEvents.mockResolvedValue([
      request({ requestId: "one", firstTokenLatencyMs: 800, statusCode: 200 }),
      request({ requestId: "two", firstTokenLatencyMs: 1200, statusCode: 500 }),
    ]);
    render(<OverviewPage overview={overview} providers={providers} />);

    expect(await screen.findByText("请求成功率 50.0%")).toBeVisible();
    expect(screen.getByText("首字延迟 P50 1.00 秒")).toBeVisible();
    expect(screen.getByText("今日请求 2")).toBeVisible();
  });

  it("rolls all three request statistics while keeping units and percent static", async () => {
    listRequestEvents.mockResolvedValue([
      request({ requestId: "one", firstTokenLatencyMs: 800, statusCode: 200 }),
      request({ requestId: "two", firstTokenLatencyMs: 1200, statusCode: 500 }),
    ]);
    render(<OverviewPage overview={overview} providers={providers} />);

    const today = await screen.findByText("今日请求 2");
    expect(today.closest(".rolling-number")).toHaveAttribute("data-display-value", "2");

    const p50 = screen.getByText("首字延迟 P50 1.00 秒");
    expect(p50.closest(".rolling-number")).toHaveAttribute("data-display-value", "1.00");
    expect(screen.getByText("s", { selector: ".overview-stat__suffix" }))
      .toHaveAttribute("aria-hidden", "true");

    const successRate = screen.getByText("请求成功率 50.0%");
    expect(successRate.closest(".rolling-number")).toHaveAttribute("data-display-value", "50.0");
    expect(screen.getByText("%", { selector: ".overview-stat__suffix" }))
      .toHaveAttribute("aria-hidden", "true");
  });

  it("keeps the millisecond unit outside the rolling P50 number", async () => {
    listRequestEvents.mockResolvedValue([
      request({ firstTokenLatencyMs: 640, statusCode: 200 }),
    ]);
    render(<OverviewPage overview={overview} providers={providers} />);

    const p50 = await screen.findByText("首字延迟 P50 640 毫秒");
    expect(p50.closest(".rolling-number")).toHaveAttribute("data-display-value", "640");
    expect(screen.getByText("ms", { selector: ".overview-stat__suffix" }))
      .toHaveAttribute("aria-hidden", "true");
  });

  it("keeps statistic label layout rules out of rolling number internals", () => {
    expect(globalCss).toMatch(/\.overview-stats article > span\s*\{/);
    expect(globalCss).toMatch(/\.overview-stats--instrument article > span\s*\{/);
    expect(globalCss).not.toMatch(/\.overview-stats span\s*\{/);
    expect(globalCss).not.toMatch(/\.overview-stats--instrument span\s*\{/);
  });

  it("does not poll clients or request history", async () => {
    vi.useFakeTimers();
    render(<OverviewPage overview={overview} providers={providers} />);
    await act(async () => { await Promise.resolve(); });
    expect(listClients).toHaveBeenCalledTimes(1);
    expect(listRequestEvents).toHaveBeenCalledTimes(1);

    act(() => { vi.advanceTimersByTime(10_000); });
    expect(listClients).toHaveBeenCalledTimes(1);
    expect(listRequestEvents).toHaveBeenCalledTimes(1);
  });
});
