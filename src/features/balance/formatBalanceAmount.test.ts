import { formatBalanceAmount } from "./formatBalanceAmount";

describe("余额展示格式", () => {
  it("最多保留两位小数且不补零", () => {
    expect(formatBalanceAmount("318.96267484")).toBe("318.96");
    expect(formatBalanceAmount("12.5")).toBe("12.5");
    expect(formatBalanceAmount("8")).toBe("8");
  });
});
