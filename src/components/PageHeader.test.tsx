import { render, screen } from "@testing-library/react";
import { PageHeader } from "./PageHeader";

describe("PageHeader", () => {
  it("显示标题和动作，不添加解释性副标题", () => {
    render(<PageHeader actions={<button type="button">刷新</button>} title="供应商" />);
    expect(screen.getByRole("heading", { level: 1, name: "供应商" })).toBeVisible();
    expect(screen.getByRole("button", { name: "刷新" })).toBeVisible();
    expect(screen.queryByText(/供应商管理|连接配置/)).not.toBeInTheDocument();
  });

  it("没有动作时不创建动作区并保留必要摘要", () => {
    const { container } = render(<PageHeader summary={<span>部分数据</span>} title="用量与余额" />);
    expect(container.querySelector(".page-header__actions")).not.toBeInTheDocument();
    expect(screen.getByText("部分数据")).toBeVisible();
  });
});
