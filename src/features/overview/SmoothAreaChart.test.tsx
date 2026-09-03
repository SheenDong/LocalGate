import { fireEvent, render, screen } from "@testing-library/react";
import { SmoothAreaChart } from "./SmoothAreaChart";

describe("SmoothAreaChart", () => {
  it("使用圆弧路径、浅色面积和可键盘访问的点位明细", () => {
    const { container } = render(
      <SmoothAreaChart
        ariaLabel="总 Token 趋势"
        points={[{ label: "08:00", value: 10 }, { label: "09:00", value: 30 }, { label: "10:00", value: 20 }]}
        valueLabel={(value) => `${value} Token`}
      />,
    );
    expect(container.querySelector("path[data-series='line']")?.getAttribute("d")).toContain("C");
    expect(container.querySelector("linearGradient")).toBeInTheDocument();
    expect(screen.getByLabelText("09:00，30 Token")).toHaveAttribute("tabindex", "0");
    fireEvent.focus(screen.getByLabelText("09:00，30 Token"));
    expect(screen.getByRole("tooltip")).toHaveTextContent("09:00");
  });

  it("没有数据时保留稳定的空绘图区", () => {
    const { container } = render(<SmoothAreaChart ariaLabel="空趋势" points={[]} valueLabel={(value) => String(value)} />);
    expect(container.querySelector("path[data-series='line']")?.getAttribute("d")).toBe("");
    expect(screen.getByRole("img", { name: "空趋势" })).toBeVisible();
  });
});
