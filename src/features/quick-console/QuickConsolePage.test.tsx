import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { QuickConsolePage, type QuickConsoleSource } from "./QuickConsolePage";
import { commands } from "../../lib/commands";
import type { OverviewSnapshot, RequestEventSummary } from "../../lib/contracts";

const { listen, getOverview, listRequestEvents, openConsole, setRouterRunning, exitApp } = vi.hoisted(() => ({
  listen: vi.fn(),
  getOverview: vi.fn(),
  listRequestEvents: vi.fn(),
  openConsole: vi.fn(),
  setRouterRunning: vi.fn(),
  exitApp: vi.fn(),
}));

vi.mock("@tauri-apps/api/event", () => ({ listen }));
vi.mock("../../lib/commands", () => ({ commands: { getOverview, listRequestEvents, openConsole, setRouterRunning, exitApp } }));

const overview: OverviewSnapshot = {
  routerRunning: true,
  routerStatus: "running",
  openaiAddr: "127.0.0.1:8317",
  anthropicAddr: "127.0.0.1:8318",
  availableEndpoints: 2,
  totalEndpoints: 2,
};

function request(overrides: Partial<RequestEventSummary> = {}): RequestEventSummary {
  return {
    requestId: "request-1",
    startedAt: String(Math.floor(Date.now() / 1000)),
    client: "Codex",
    protocol: "openai",
    requestPath: "/v1/responses",
    model: "gpt-test",
    streaming: true,
    providerName: "Primary",
    statusCode: 200,
    totalLatencyMs: 420,
    firstTokenLatencyMs: 180,
    retryCount: 0,
    failoverChain: [],
    bytes: 128,
    ...overrides,
  };
}

function source(overview: OverviewSnapshot, events: RequestEventSummary[] = []): QuickConsoleSource {
  return {
    refresh: vi.fn(async () => ({ overview, events })),
  };
}

describe("quick console page", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    listen.mockResolvedValue(() => undefined);
  });

  it("renders loading then running status, statistics and services", async () => {
    const quickSource = source(overview, [request()]);
    render(<QuickConsolePage source={quickSource} />);

    expect(await screen.findByText("运行中")).toBeInTheDocument();
    expect(screen.getByText("今日请求").previousElementSibling).toHaveTextContent("1");
    expect(screen.getAllByText("正常")).toHaveLength(2);
    expect(screen.getByText("Codex → Primary")).toBeInTheDocument();
    expect(quickSource.refresh).toHaveBeenCalledTimes(1);
  });

  it("shows empty requests without inventing history", async () => {
    render(<QuickConsolePage source={source(overview, [])} />);

    expect(await screen.findByText("暂无请求记录")).toBeInTheDocument();
  });

  it("shows an explicit retry state when data loading fails", async () => {
    render(<QuickConsolePage source={{ refresh: vi.fn().mockRejectedValue(new Error("offline")) }} />);

    expect(await screen.findByText("快捷窗口数据读取失败。")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "重试" })).toBeInTheDocument();
  });

  it("opens the request history page from the view-all action", async () => {
    render(<QuickConsolePage source={source(overview, [])} />);
    fireEvent.click(await screen.findByRole("button", { name: "查看全部" }));

    await waitFor(() => expect(openConsole).toHaveBeenCalledWith("requests"));
  });

  it("opens the overview from the primary console action", async () => {
    render(<QuickConsolePage source={source(overview, [])} />);
    fireEvent.click(await screen.findByRole("button", { name: "打开控制台" }));

    await waitFor(() => expect(openConsole).toHaveBeenCalledWith("overview"));
  });

  it("stops the router and refreshes the snapshot", async () => {
    setRouterRunning.mockResolvedValue({
      ...overview,
      routerRunning: false,
      routerStatus: "stopped",
    });
    const stopped = { ...overview, routerRunning: false, routerStatus: "stopped" as const };
    const quickSource = {
      refresh: vi.fn().mockResolvedValueOnce({ overview, events: [] }).mockResolvedValueOnce({ overview: stopped, events: [] }),
    };
    render(<QuickConsolePage source={quickSource} />);
    fireEvent.click(await screen.findByRole("button", { name: "停止 Router" }));

    await waitFor(() => expect(setRouterRunning).toHaveBeenCalledWith(false));
    await waitFor(() => expect(quickSource.refresh).toHaveBeenCalledTimes(2));
    expect((await screen.findAllByText("已停止")).length).toBeGreaterThan(0);
  });

  it("exposes app exit through the explicit quit action", async () => {
    render(<QuickConsolePage source={source(overview, [])} />);
    fireEvent.click(await screen.findByRole("button", { name: "退出" }));

    await waitFor(() => expect(exitApp).toHaveBeenCalledTimes(1));
  });
});
