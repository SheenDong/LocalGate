import { formatBalanceUpdatedAt, formatBalanceUpdatedAtTitle } from "./formatBalanceUpdatedAt";

describe("余额更新时间格式化", () => {
  const now = new Date("2026-08-18T12:00:00+08:00").getTime();

  it.each([
    [now - 30_000, "刚刚"],
    [now - 5 * 60_000, "5 分钟前"],
    [now - 3 * 60 * 60_000, "3 小时前"],
    [now - 4 * 24 * 60 * 60_000, "4 天前"],
  ])("将查询时间 %s 显示为 %s", (queriedAt, expected) => {
    expect(formatBalanceUpdatedAt(queriedAt, now)).toBe(expected);
  });

  it("时间缺失时显示统一占位", () => {
    expect(formatBalanceUpdatedAt(null, now)).toBe("--");
    expect(formatBalanceUpdatedAt(Number.NaN, now)).toBe("--");
  });

  it("未来时间按刚刚处理", () => {
    expect(formatBalanceUpdatedAt(now + 60_000, now)).toBe("刚刚");
  });

  it("精确时间作为上次更新时间提示", () => {
    expect(formatBalanceUpdatedAtTitle(now)).toMatch(/^上次更新：/);
    expect(formatBalanceUpdatedAtTitle(null)).toBeUndefined();
  });
});
