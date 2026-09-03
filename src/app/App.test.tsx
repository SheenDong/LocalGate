import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, vi } from "vitest";
import { commands } from "../lib/commands";
import { App } from "./App";

afterEach(() => vi.restoreAllMocks());

describe("application shell", () => {
  it("exposes the approved primary navigation", () => {
    const { container } = render(<App />);

    expect(container.querySelector(".sidebar")).toHaveClass("sidebar--dock");

    for (const label of [
      "运行总览",
      "供应商",
      "客户端接入",
      "请求记录",
      "设置",
    ]) {
      expect(screen.getByRole("button", { name: label })).toBeVisible();
    }

    expect(screen.queryByRole("button", { name: "用量与余额" })).not.toBeInTheDocument();
  });

  it("设置页启停 Router 后同步更新 Dock 状态", async () => {
    vi.spyOn(commands, "getOverview").mockResolvedValue({
      routerRunning: true,
      openaiAddr: "127.0.0.1:8317",
      anthropicAddr: "127.0.0.1:8318",
      availableEndpoints: 0,
      totalEndpoints: 0,
    });
    vi.spyOn(commands, "getSettings").mockResolvedValue({
      routerRunning: true,
      loginStart: false,
      openaiAddr: "127.0.0.1:8317",
      anthropicAddr: "127.0.0.1:8318",
    });
    vi.spyOn(commands, "setRouterRunning").mockResolvedValue({
      routerRunning: false,
      loginStart: false,
      openaiAddr: "127.0.0.1:8317",
      anthropicAddr: "127.0.0.1:8318",
    });

    render(<App />);

    expect(await screen.findByRole("status", { name: "Router 运行状态：Running" })).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "设置" }));
    fireEvent.click(await screen.findByRole("button", { name: "停止 Router" }));

    expect(await screen.findByRole("status", { name: "Router 运行状态：Stopped" })).toBeVisible();
  });
});
