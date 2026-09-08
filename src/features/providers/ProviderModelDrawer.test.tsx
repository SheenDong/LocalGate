import { fireEvent, render, screen, within } from "@testing-library/react";
import type { ProviderModelDraft } from "../../lib/contracts";
import { ProviderModelDrawer } from "./ProviderModelDrawer";

const openAiModel = (id: string, source: ProviderModelDraft["source"] = "discovered"): ProviderModelDraft => ({
  protocol: "OpenAi",
  id,
  source,
});

describe("供应商接入模型抽屉", () => {
  beforeEach(() => {
    const host = document.createElement("div");
    host.id = "app-overlay-host";
    document.body.append(host);
  });

  afterEach(() => {
    document.getElementById("app-overlay-host")?.remove();
  });

  it("发现模型默认不接入且搜索不会清除不可见的已选模型", () => {
    const onApply = vi.fn();
    render(
      <ProviderModelDrawer
        catalogError=""
        catalogState="success"
        discovered={[openAiModel("model-a"), openAiModel("model-b"), openAiModel("model-c")]}
        onApply={onApply}
        onClose={vi.fn()}
        onRefresh={vi.fn()}
        open
        protocol="OpenAi"
        selected={[openAiModel("model-a")]}
        trigger={null}
      />,
    );

    expect(screen.getByRole("checkbox", { name: /model-a/ })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: /model-b/ })).not.toBeChecked();
    fireEvent.change(screen.getByRole("searchbox", { name: "搜索模型" }), { target: { value: "model-c" } });
    fireEvent.click(screen.getByRole("checkbox", { name: /model-c/ }));
    fireEvent.change(screen.getByRole("searchbox", { name: "搜索模型" }), { target: { value: "model-b" } });

    expect(screen.queryByRole("checkbox", { name: /model-c/ })).not.toBeInTheDocument();
    expect(screen.getByText("已选择 2 个")).toBeVisible();
    expect(onApply).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "应用选择" }));

    expect(onApply).toHaveBeenCalledWith([
      openAiModel("model-a"),
      openAiModel("model-c"),
    ]);
  });

  it("目录不支持时允许连续手工添加、拒绝重复并删除模型", () => {
    const onApply = vi.fn();
    render(
      <ProviderModelDrawer
        catalogError="模型列表不可用"
        catalogState="unsupported"
        discovered={[]}
        onApply={onApply}
        onClose={vi.fn()}
        onRefresh={vi.fn()}
        open
        protocol="OpenAi"
        selected={[]}
        trigger={null}
      />,
    );

    expect(screen.getByRole("tab", { name: "自定义模型" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByText("供应商未提供模型列表")).toBeVisible();

    fireEvent.change(screen.getByRole("textbox", { name: "自定义模型 ID" }), { target: { value: "  Model-X  " } });
    fireEvent.click(screen.getByRole("button", { name: "添加" }));
    fireEvent.change(screen.getByRole("textbox", { name: "自定义模型 ID" }), { target: { value: "Model-X" } });
    fireEvent.click(screen.getByRole("button", { name: "添加" }));
    expect(screen.getByRole("status")).toHaveTextContent("该模型已在接入集合中");

    fireEvent.change(screen.getByRole("textbox", { name: "自定义模型 ID" }), { target: { value: "model-x" } });
    fireEvent.click(screen.getByRole("button", { name: "添加" }));
    expect(screen.getByText("已选择 2 个")).toBeVisible();

    fireEvent.click(screen.getByRole("button", { name: "删除自定义模型 Model-X" }));
    fireEvent.click(screen.getByRole("button", { name: "应用选择" }));

    expect(onApply).toHaveBeenCalledWith([openAiModel("model-x", "manual")]);
  });

  it("刷新目录返回时保留抽屉内尚未应用的选择", () => {
    const props = {
      catalogError: "",
      onApply: vi.fn(),
      onClose: vi.fn(),
      onRefresh: vi.fn(),
      open: true,
      protocol: "OpenAi" as const,
      selected: [openAiModel("model-a")],
      trigger: null,
    };
    const { rerender } = render(
      <ProviderModelDrawer {...props} catalogState="loading" discovered={[]} />,
    );

    fireEvent.click(screen.getByRole("checkbox", { name: /model-a/ }));
    expect(screen.getByText("已选择 0 个")).toBeVisible();

    rerender(
      <ProviderModelDrawer {...props} catalogState="success" discovered={[openAiModel("model-a"), openAiModel("model-b")]} />,
    );

    expect(screen.getByRole("checkbox", { name: /model-a/ })).not.toBeChecked();
    expect(screen.getByText("已选择 0 个")).toBeVisible();
  });

  it("脏草稿使用应用内确认弹窗后允许放弃更改", async () => {
    const onClose = vi.fn();
    render(
      <ProviderModelDrawer
        catalogError=""
        catalogState="success"
        discovered={[openAiModel("model-a"), openAiModel("model-b")]}
        onApply={vi.fn()}
        onClose={onClose}
        onRefresh={vi.fn()}
        open
        protocol="OpenAi"
        selected={[openAiModel("model-a")]}
        trigger={null}
      />,
    );

    fireEvent.click(screen.getByRole("checkbox", { name: /model-b/ }));
    fireEvent.click(screen.getByRole("button", { name: "关闭" }));
    const confirmation = await screen.findByRole("dialog", { name: "放弃未保存的模型选择？" });
    fireEvent.click(within(confirmation).getByRole("button", { name: "放弃更改" }));

    expect(onClose).toHaveBeenCalledOnce();
  });
});
