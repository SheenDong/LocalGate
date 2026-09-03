import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { vi } from "vitest";
import { commands } from "../../lib/commands";
import type { SettingsSnapshot } from "../../lib/contracts";
import { SettingsPage } from "./SettingsPage";

const snapshot: SettingsSnapshot = {
  openaiAddr: "127.0.0.1:8317",
  anthropicAddr: "127.0.0.1:8318",
  routerRunning: true,
  loginStart: false,
};

beforeEach(() => {
  vi.spyOn(commands, "getSettings").mockResolvedValue(snapshot);
  vi.spyOn(commands, "setRouterRunning").mockResolvedValue({ ...snapshot, routerRunning: false });
  vi.spyOn(commands, "setLoginStart").mockResolvedValue(undefined);
});

afterEach(() => vi.restoreAllMocks());

describe("SettingsPage", () => {
  it("显示真实 Router 状态并执行启停", async () => {
    render(<SettingsPage />);
    expect(await screen.findByText("正在运行")).toBeVisible();
    const stop = screen.getByRole("button", { name: "停止 Router" });
    fireEvent.click(stop);
    expect(stop).toBeDisabled();
    await waitFor(() => expect(commands.setRouterRunning).toHaveBeenCalledWith(false));
    expect(await screen.findByText("已停止")).toBeVisible();
    expect(screen.getByRole("button", { name: "启动 Router" })).toBeEnabled();
  });

  it("启停失败时保持事实状态并显示错误", async () => {
    vi.spyOn(commands, "setRouterRunning").mockRejectedValueOnce(new Error("端口被占用"));
    render(<SettingsPage />);
    fireEvent.click(await screen.findByRole("button", { name: "停止 Router" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("端口被占用");
    expect(screen.getByText("正在运行")).toBeVisible();
  });

  it("使用真实 checkbox 更新登录时启动", async () => {
    render(<SettingsPage />);
    const loginStart = await screen.findByRole("checkbox", { name: "登录时启动" });
    expect(loginStart).not.toBeChecked();
    fireEvent.click(loginStart);
    await waitFor(() => expect(commands.setLoginStart).toHaveBeenCalledWith(true));
    expect(loginStart).toBeChecked();
  });
});
