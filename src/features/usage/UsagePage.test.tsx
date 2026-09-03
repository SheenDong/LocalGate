import { fireEvent, render, screen } from "@testing-library/react";
import type { BalanceCatalog } from "../balance/useBalanceCatalog";
import type { BalanceState, ProviderSummary } from "../../lib/contracts";
import { UsagePage } from "./UsagePage";

function provider(id: string, name: string): ProviderSummary {
  return {
    id, name, enabled: true, hasApiKey: true, protocols: ["OpenAi"], health: "Unknown",
    models: [], validationModels: [], endpoints: [], websiteUrl: "", baseUrl: "", fullUrl: false, useSystemProxy: false,
    logoState: "Missing", logoVersion: null, capabilityValidations: [], missingCapabilities: [],
  };
}

function state(providerId: string, status: BalanceState["status"], amount: string | null, unit: string | null): BalanceState {
  return { providerId, version: 1, status, amount, unit, queriedAt: 100, error: status === "failed" ? "查询失败" : null };
}

describe("用量与余额", () => {
  it("首次渲染不查询并按单位只合计成功状态", () => {
    const query = vi.fn();
    const balances: BalanceCatalog = {
      states: {
        usd1: state("usd1", "success", "10.46267484", "USD"),
        usd2: state("usd2", "success", "2.5", "USD"),
        cny: state("cny", "success", "8", "CNY"),
        failed: state("failed", "failed", null, null),
        disabled: state("disabled", "disabled", null, null),
        unconfigured: state("unconfigured", "unconfigured", null, null),
      },
      loading: false,
      error: "",
      query,
    };
    const providers = [provider("usd1", "A"), provider("usd2", "B"), provider("cny", "C"), provider("failed", "D"), provider("disabled", "E"), provider("unconfigured", "F")];

    render(<UsagePage balances={balances} providers={providers} />);

    expect(query).not.toHaveBeenCalled();
    expect(screen.getByText("USD 12.96")).toBeVisible();
    expect(screen.getByText("USD 10.46")).toBeVisible();
    expect(screen.getByText("USD 2.5")).toBeVisible();
    expect(screen.getAllByText("CNY 8")).toHaveLength(2);
    expect(screen.getAllByText("查询失败")).toHaveLength(2);
    expect(screen.getByText("3 / 5")).toBeVisible();
    expect(screen.getByText("已获取余额")).toBeVisible();

    fireEvent.click(screen.getByRole("button", { name: "刷新全部余额" }));
    expect(query).toHaveBeenCalledTimes(4);
  });
});
