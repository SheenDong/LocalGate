const MINUTE_MS = 60_000;
const HOUR_MS = 60 * MINUTE_MS;
const DAY_MS = 24 * HOUR_MS;

export function formatBalanceUpdatedAt(queriedAt: number | null, now = Date.now()): string {
  if (queriedAt === null || !Number.isFinite(queriedAt)) return "--";

  const elapsed = Math.max(0, now - queriedAt);
  if (elapsed < MINUTE_MS) return "刚刚";
  if (elapsed < HOUR_MS) return `${Math.floor(elapsed / MINUTE_MS)} 分钟前`;
  if (elapsed < DAY_MS) return `${Math.floor(elapsed / HOUR_MS)} 小时前`;
  return `${Math.floor(elapsed / DAY_MS)} 天前`;
}

export function formatBalanceUpdatedAtTitle(queriedAt: number | null): string | undefined {
  if (queriedAt === null || !Number.isFinite(queriedAt)) return undefined;
  return `上次更新：${new Date(queriedAt).toLocaleString("zh-CN")}`;
}
