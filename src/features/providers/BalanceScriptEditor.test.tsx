import { render, screen } from "@testing-library/react";
import { EditorView } from "@codemirror/view";
import { BalanceScriptEditor } from "./BalanceScriptEditor";

describe("余额脚本编辑器", () => {
  it("显示受控脚本文档并支持外部更新", () => {
    const onChange = vi.fn();
    const { rerender } = render(<BalanceScriptEditor onChange={onChange} value="const first = 1;" />);
    expect(screen.getByLabelText("余额查询脚本").textContent).toContain("const first = 1;");

    rerender(<BalanceScriptEditor onChange={onChange} value="const second = 2;" />);
    expect(screen.getByLabelText("余额查询脚本").textContent).toContain("const second = 2;");
    expect(onChange).not.toHaveBeenCalled();
  });

  it("编辑文档时触发 onChange，禁用时关闭 contenteditable", async () => {
    const onChange = vi.fn();
    const { container, rerender } = render(<BalanceScriptEditor onChange={onChange} value="" />);
    const content = container.querySelector(".cm-content") as HTMLElement;
    EditorView.findFromDOM(content)?.dispatch({ changes: { from: 0, insert: "x" } });
    expect(onChange).toHaveBeenCalledWith("x");

    rerender(<BalanceScriptEditor disabled onChange={onChange} value="x" />);
    expect(container.querySelector(".cm-content")).toHaveAttribute("contenteditable", "false");
  });
});
