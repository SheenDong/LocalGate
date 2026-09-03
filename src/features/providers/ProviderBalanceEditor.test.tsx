import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import type { BalanceQueryConfig } from "../../lib/contracts";
import { ProviderBalanceEditor, defaultBalanceDraft } from "./ProviderBalanceEditor";

function ControlledEditor({
  initial = defaultBalanceDraft("provider-1"),
  onValidate = vi.fn(),
  validationContext = "initial-context",
}: {
  initial?: BalanceQueryConfig;
  onValidate?: (draft: BalanceQueryConfig) => Promise<{ amount: string; unit: string; statusCode: number; latencyMs: number }>;
  validationContext?: string;
}) {
  const [draft, setDraft] = useState(initial);
  return (
    <ProviderBalanceEditor
      apiKey="sk-test"
      baseUrl="https://api.example.com"
      draft={draft}
      hasApiKey
      onChange={setDraft}
      onValidate={onValidate}
      validationContext={validationContext}
    />
  );
}

describe("供应商余额配置", () => {
  it("默认展开单一查询脚本且不显示分散请求字段", () => {
    render(<ControlledEditor />);

    expect(screen.getByLabelText("启用余额查询")).not.toBeChecked();
    expect(screen.getByLabelText("查询间隔（分钟）")).toHaveValue(30);
    expect(screen.queryByRole("button", { name: "测试查询" })).not.toBeInTheDocument();
    expect(screen.getByLabelText("余额查询脚本")).toHaveTextContent("request");
    expect(screen.getByLabelText("余额查询脚本")).toHaveTextContent("extractor(response)");
    expect(screen.queryByLabelText("余额查询地址")).not.toBeInTheDocument();
    expect(screen.queryByText("请求头")).not.toBeInTheDocument();
    expect(screen.getByText("{{baseUrl}}")).toBeInTheDocument();
    expect(screen.getByText("https://api.example.com")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "显示余额查询 API Key 明文" })).toBeEnabled();
  });

  it("开启验证失败时保持关闭并显示原因", async () => {
    const onValidate = vi.fn().mockRejectedValue(new Error("上游返回 401"));
    render(<ControlledEditor onValidate={onValidate} />);

    fireEvent.click(screen.getByLabelText("启用余额查询"));

    await waitFor(() => expect(onValidate).toHaveBeenCalledTimes(1));
    expect(screen.getByLabelText("启用余额查询")).not.toBeChecked();
    expect(await screen.findByRole("alert")).toHaveTextContent("上游返回 401");
  });

  it("只有验证成功后才开启", async () => {
    const onValidate = vi.fn().mockResolvedValue({ amount: "12.567", unit: "USD", statusCode: 200, latencyMs: 8 });
    render(<ControlledEditor onValidate={onValidate} />);

    fireEvent.click(screen.getByLabelText("启用余额查询"));

    await waitFor(() => expect(screen.getByLabelText("启用余额查询")).toBeChecked());
    expect(screen.getByText("查询成功：12.57 USD")).toBeInTheDocument();
  });

  it("修改已启用配置后立即关闭等待重新验证", () => {
    const initial = { ...defaultBalanceDraft("provider-1"), enabled: true };
    render(<ControlledEditor initial={initial} />);

    fireEvent.change(screen.getByLabelText("查询间隔（分钟）"), { target: { value: "45" } });

    expect(screen.getByLabelText("启用余额查询")).not.toBeChecked();
    expect(screen.getByText("配置已修改，需要重新验证")).toBeInTheDocument();
  });

  it("验证期间上下文变化时丢弃迟到的成功结果", async () => {
    let resolveValidation: ((result: { amount: string; unit: string; statusCode: number; latencyMs: number }) => void) | undefined;
    const onValidate = vi.fn(() => new Promise<{ amount: string; unit: string; statusCode: number; latencyMs: number }>((resolve) => { resolveValidation = resolve; }));
    const { rerender } = render(<ControlledEditor onValidate={onValidate} validationContext="context-a" />);
    fireEvent.click(screen.getByLabelText("启用余额查询"));
    await waitFor(() => expect(onValidate).toHaveBeenCalledTimes(1));

    rerender(<ControlledEditor onValidate={onValidate} validationContext="context-b" />);
    resolveValidation?.({ amount: "12.5", unit: "USD", statusCode: 200, latencyMs: 8 });

    await waitFor(() => expect(screen.getByLabelText("启用余额查询")).not.toBeDisabled());
    expect(screen.getByLabelText("启用余额查询")).not.toBeChecked();
    expect(screen.queryByText("查询成功：12.5 USD")).not.toBeInTheDocument();
  });
});
