import type { Protocol } from "../../lib/contracts";

export type ProviderAddressField =
  | "公共地址"
  | "完整 URL"
  | "OpenAI 覆盖地址"
  | "Anthropic 覆盖地址";

export function effectiveProviderAddress(baseUrl: string, overrideUrl: string) {
  return overrideUrl.trim() || baseUrl.trim();
}

export function protocolsAffectedByBaseUrl(
  overrides: Record<Protocol, string>,
): Protocol[] {
  return (["OpenAi", "Anthropic"] as const).filter(
    (protocol) => !overrides[protocol].trim(),
  );
}

export function protocolsInvalidatedByChange(
  field: ProviderAddressField,
  overrides: Record<Protocol, string>,
  enabled: Protocol[],
): Protocol[] {
  const affected: readonly Protocol[] =
    field === "完整 URL"
      ? (["OpenAi", "Anthropic"] as const)
      : field === "公共地址"
        ? protocolsAffectedByBaseUrl(overrides)
        : [field === "OpenAI 覆盖地址" ? "OpenAi" : "Anthropic"];
  return affected.filter((protocol) => enabled.includes(protocol));
}
