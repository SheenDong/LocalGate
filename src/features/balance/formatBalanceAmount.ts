const balanceAmountFormatter = new Intl.NumberFormat("en-US", {
  maximumFractionDigits: 2,
  useGrouping: false,
});

export function formatBalanceAmount(amount: string | number): string {
  const value = typeof amount === "number" ? amount : Number(amount);
  return Number.isFinite(value) ? balanceAmountFormatter.format(value) : String(amount);
}
