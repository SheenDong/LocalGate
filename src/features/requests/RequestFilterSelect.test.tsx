import { fireEvent, render, screen } from "@testing-library/react";
import { RequestFilterSelect } from "./RequestFilterSelect";

describe("request filter select", () => {
  beforeEach(() => {
    const host = document.createElement("div");
    host.id = "app-overlay-host";
    document.body.appendChild(host);
  });

  afterEach(() => {
    document.getElementById("app-overlay-host")?.remove();
  });

  it("searches options and confirms one selection", () => {
    const onChange = vi.fn();
    render(<RequestFilterSelect
      label="供应商"
      value=""
      options={[
        { value: "", label: "全部供应商" },
        { value: "provider-input", label: "INPUT" },
        { value: "provider-other", label: "Other" },
      ]}
      onChange={onChange}
    />);

    fireEvent.click(screen.getByRole("button", { name: "供应商：全部供应商" }));
    fireEvent.change(screen.getByRole("searchbox", { name: "搜索供应商" }), {
      target: { value: "inp" },
    });
    expect(screen.queryByRole("option", { name: "Other" })).toBeNull();
    fireEvent.click(screen.getByRole("option", { name: "INPUT" }));
    expect(onChange).toHaveBeenCalledWith("provider-input");
  });

  it("closes with Escape without changing the selection", () => {
    const onChange = vi.fn();
    render(<RequestFilterSelect
      label="模型"
      value=""
      options={[
        { value: "", label: "全部模型" },
        { value: "model", label: "gpt-5.6-sol" },
      ]}
      onChange={onChange}
    />);

    fireEvent.click(screen.getByRole("button", { name: "模型：全部模型" }));
    fireEvent.change(screen.getByRole("searchbox", { name: "搜索模型" }), {
      target: { value: "gpt" },
    });
    fireEvent.keyDown(document, { key: "Escape" });

    expect(screen.queryByRole("listbox", { name: "模型选项" })).toBeNull();
    expect(onChange).not.toHaveBeenCalled();
  });

  it("supports keyboard selection", () => {
    const onChange = vi.fn();
    render(<RequestFilterSelect
      label="客户端"
      value=""
      options={[
        { value: "", label: "全部客户端" },
        { value: "Codex", label: "Codex" },
      ]}
      onChange={onChange}
    />);

    fireEvent.click(screen.getByRole("button", { name: "客户端：全部客户端" }));
    const search = screen.getByRole("searchbox", { name: "搜索客户端" });
    fireEvent.keyDown(search, { key: "ArrowDown" });
    fireEvent.keyDown(search, { key: "Enter" });

    expect(onChange).toHaveBeenCalledWith("Codex");
  });

  it("distinguishes loading, error, unavailable, and no-match states", () => {
    const { rerender } = render(<RequestFilterSelect
      label="模型"
      value=""
      options={[]}
      status="loading"
      onChange={vi.fn()}
    />);
    fireEvent.click(screen.getByRole("button", { name: "模型：正在加载选项" }));
    expect(screen.getAllByText("正在加载选项")).toHaveLength(2);

    fireEvent.keyDown(document, { key: "Escape" });
    const onRetry = vi.fn();
    rerender(<RequestFilterSelect
      label="模型"
      value=""
      options={[]}
      status="error"
      errorMessage="模型选项加载失败"
      onRetry={onRetry}
      onChange={vi.fn()}
    />);
    fireEvent.click(screen.getByRole("button", { name: "模型：加载失败" }));
    expect(screen.getByText("模型选项加载失败")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "重新加载" }));
    expect(onRetry).toHaveBeenCalledTimes(1);

    fireEvent.keyDown(document, { key: "Escape" });
    rerender(<RequestFilterSelect
      label="模型"
      value=""
      options={[{ value: "", label: "全部模型" }]}
      status="ready"
      onChange={vi.fn()}
    />);
    fireEvent.click(screen.getByRole("button", { name: "模型：全部模型" }));
    expect(screen.getByText("暂无可用选项")).toBeVisible();

    fireEvent.keyDown(document, { key: "Escape" });
    rerender(<RequestFilterSelect
      label="模型"
      value=""
      options={[
        { value: "", label: "全部模型" },
        { value: "model", label: "gpt-5.6-sol" },
      ]}
      status="ready"
      onChange={vi.fn()}
    />);
    fireEvent.click(screen.getByRole("button", { name: "模型：全部模型" }));
    fireEvent.change(screen.getByRole("searchbox", { name: "搜索模型" }), {
      target: { value: "claude" },
    });
    expect(screen.getByText("无匹配项")).toBeVisible();
  });
});
