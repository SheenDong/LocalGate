import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { RequestEventSummary, RequestFilterOptions, RequestLogPage, RequestLogQuery } from "../../lib/contracts";
import { RequestsPage } from "./RequestsPage";

const { queryRequestEvents, listRequestFilterOptions } = vi.hoisted(() => ({
  queryRequestEvents: vi.fn<(query: RequestLogQuery) => Promise<RequestLogPage>>(),
  listRequestFilterOptions: vi.fn<() => Promise<RequestFilterOptions>>(),
}));

vi.mock("../../lib/commands", () => ({
  commands: { queryRequestEvents, listRequestFilterOptions },
}));

const filterOptions: RequestFilterOptions = {
  clients: ["Codex", "OpenCode"],
  providers: [
    { providerId: "provider-input", name: "INPUT" },
    { providerId: "provider-other", name: "Other" },
  ],
  models: [
    { providerId: "provider-input", providerName: "INPUT", model: "gpt-5.6-sol" },
    { providerId: "provider-other", providerName: "Other", model: "claude-sonnet" },
  ],
};

function request(overrides: Partial<RequestEventSummary> = {}): RequestEventSummary {
  return {
    requestId: "request-1", startedAt: "1710000000", client: "OpenCode", protocol: "openai",
    requestPath: "/v1/chat/completions", model: "gpt-5.6-sol", streaming: true,
    providerId: "provider-input", providerName: "INPUT", statusCode: 200,
    inputTokens: 1280, outputTokens: 640, cacheReadTokens: 320,
    firstTokenLatencyMs: 1100, totalLatencyMs: 5000, retryCount: 0,
    failoverChain: [], bytes: 1024, ...overrides,
  };
}

function page(overrides: Partial<RequestLogPage> = {}): RequestLogPage {
  return { items: [request()], totalCount: 1, page: 1, pageSize: 10, ...overrides };
}

describe("requests page", () => {
  beforeEach(() => {
    const host = document.createElement("div");
    host.id = "app-overlay-host";
    document.body.appendChild(host);
    listRequestFilterOptions.mockReset().mockResolvedValue(filterOptions);
    queryRequestEvents.mockReset().mockResolvedValue(page());
  });

  afterEach(() => document.getElementById("app-overlay-host")?.remove());

  it("shows provider snapshots without internal ids or detail interaction", async () => {
    const { container } = render(<RequestsPage />);
    expect(await screen.findByText("INPUT")).toBeVisible();
    expect(screen.queryByText(/provider-input/)).toBeNull();
    expect(screen.queryByText("请求详情")).toBeNull();
    const row = container.querySelector(".request-table__row");
    expect(row).not.toHaveAttribute("role", "button");
    expect(row?.querySelector("button")).toBeNull();
  });

  it("does not highlight the first row and uses the unrouted fallback", async () => {
    queryRequestEvents.mockResolvedValueOnce(page({
      items: [request({ providerId: undefined, providerName: undefined })],
    }));
    const { container } = render(<RequestsPage />);
    expect(await screen.findByText("未路由")).toBeVisible();
    expect(screen.getByText(/OpenCode · OpenAI → 未路由 · 流式/)).toBeVisible();
    expect(container.querySelector(".request-table__row")).not.toHaveClass("is-latest");
  });

  it("keeps separate token direction semantics", async () => {
    const { container } = render(<RequestsPage />);
    await screen.findByLabelText("输入 1,280");
    expect(container.querySelector(".request-token-direction--input")).toBeVisible();
    expect(container.querySelector(".request-token-direction--output")).toBeVisible();
  });

  it("用紧凑筛选工具带直接承接表格且不重复请求摘要", async () => {
    queryRequestEvents.mockResolvedValueOnce(page({
      totalCount: 2,
      items: [request(), request({ requestId: "request-failed", statusCode: 502 })],
    }));
    const { container } = render(<RequestsPage />);

    expect(await screen.findByText("请求记录")).toBeVisible();
    const workbench = container.querySelector(".request-workbench");
    expect(workbench?.firstElementChild).toHaveClass("request-filters");
    expect(screen.queryByText(/本页.*需要处理/)).not.toBeInTheDocument();
    expect(screen.queryByText("请求遥测")).toBeNull();
    expect(screen.queryByText("只记录路由元数据，不保存 Prompt、响应或工具调用正文")).toBeNull();
    expect(screen.queryByText("请求流水")).toBeNull();
  });

  it("selecting a model also selects its provider and resets to page one", async () => {
    render(<RequestsPage />);
    await screen.findByText("INPUT");
    fireEvent.click(screen.getByRole("button", { name: "模型：全部模型" }));
    fireEvent.click(screen.getByRole("option", { name: "gpt-5.6-sol · INPUT" }));
    await waitFor(() => expect(queryRequestEvents).toHaveBeenLastCalledWith({
      client: null, providerId: "provider-input", model: "gpt-5.6-sol", page: 1,
    }));
    expect(screen.getByRole("button", { name: "供应商：INPUT" })).toBeVisible();
  });

  it("clears an incompatible model when the provider changes", async () => {
    render(<RequestsPage />);
    await screen.findByText("INPUT");
    fireEvent.click(screen.getByRole("button", { name: "模型：全部模型" }));
    fireEvent.click(screen.getByRole("option", { name: "gpt-5.6-sol · INPUT" }));
    fireEvent.click(await screen.findByRole("button", { name: "供应商：INPUT" }));
    fireEvent.click(screen.getByRole("option", { name: "Other" }));
    await waitFor(() => expect(queryRequestEvents).toHaveBeenLastCalledWith({
      client: null, providerId: "provider-other", model: null, page: 1,
    }));
    expect(screen.getByRole("button", { name: "模型：全部模型" })).toBeVisible();
  });

  it("renders the server range and loads the next page", async () => {
    queryRequestEvents.mockImplementation(async (query) => page({
      totalCount: 152, page: query.page, items: [request({ requestId: `request-${query.page}` })],
    }));
    render(<RequestsPage />);
    expect(await screen.findByText("1-10 / 共 152 条")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "下一页" }));
    await waitFor(() => expect(queryRequestEvents).toHaveBeenLastCalledWith(expect.objectContaining({ page: 2 })));
    expect(await screen.findByText("11-20 / 共 152 条")).toBeVisible();
  });

  it("keeps filters and the table header when no request matches", async () => {
    queryRequestEvents.mockImplementation(async (query) => query.client
      ? page({ items: [], totalCount: 0, page: 1 })
      : page());
    render(<RequestsPage />);
    await screen.findByText("INPUT");
    fireEvent.click(screen.getByRole("button", { name: "客户端：全部客户端" }));
    fireEvent.click(screen.getByRole("option", { name: "Codex" }));
    expect(await screen.findByText("没有匹配的请求")).toBeVisible();
    expect(screen.getByRole("button", { name: "客户端：Codex" })).toBeVisible();
    expect(screen.getByRole("columnheader", { name: "输入 / 输出" })).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "清除筛选" }));
    await waitFor(() => expect(queryRequestEvents).toHaveBeenLastCalledWith({
      client: null, providerId: null, model: null, page: 1,
    }));
  });

  it("shows filter loading failures instead of an empty-option state", async () => {
    listRequestFilterOptions.mockRejectedValueOnce(new Error("筛选选项不可用"));
    render(<RequestsPage />);
    await screen.findByText("INPUT");
    const filters = screen.getByRole("group", { name: "请求筛选" });
    expect(within(filters).getAllByRole("button", { name: /加载失败/ })).toHaveLength(3);
    fireEvent.click(within(filters).getByRole("button", { name: "供应商：加载失败" }));
    expect(screen.getByText("筛选选项不可用")).toBeVisible();
    expect(screen.queryByText("无匹配项")).toBeNull();
  });

  it("retains existing rows and filters when refresh fails", async () => {
    render(<RequestsPage />);
    expect(await screen.findByText("INPUT")).toBeVisible();
    queryRequestEvents.mockRejectedValueOnce(new Error("请求记录刷新失败"));
    fireEvent.click(screen.getByRole("button", { name: "刷新请求记录" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("请求记录刷新失败");
    expect(screen.getByText("INPUT")).toBeVisible();
    expect(screen.getByRole("button", { name: "重试加载请求记录" })).toBeVisible();
    expect(screen.getByRole("button", { name: "供应商：全部供应商" })).toBeVisible();
  });
});
