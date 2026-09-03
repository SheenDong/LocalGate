import { useEffect, useState } from "react";
import { commands } from "../../lib/commands";
import type { ProviderSummary } from "../../lib/contracts";

export type ProviderLogoSize = "list" | "overview";

export interface ProviderLogoProps {
  provider: ProviderSummary;
  size: ProviderLogoSize;
}

const dataUrlCache = new Map<string, string>();

export function ProviderLogo({ provider, size }: ProviderLogoProps) {
  const [dataUrl, setDataUrl] = useState<string | null>(null);
  const [readFailed, setReadFailed] = useState(false);

  useEffect(() => {
    let active = true;
    setReadFailed(false);
    if (provider.logoState !== "Cached" || !provider.logoVersion) {
      setDataUrl(null);
      return () => { active = false; };
    }
    const cacheKey = `${provider.id}:${provider.logoVersion}`;
    const cached = dataUrlCache.get(cacheKey);
    if (cached) {
      setDataUrl(cached);
      return () => { active = false; };
    }
    setDataUrl(null);
    commands.readProviderLogo(provider.id, provider.logoVersion)
      .then((payload) => {
        if (!active) return;
        if (!payload) {
          setReadFailed(true);
          return;
        }
        const next = `data:${payload.mimeType};base64,${payload.dataBase64}`;
        dataUrlCache.set(cacheKey, next);
        setDataUrl(next);
      })
      .catch(() => { if (active) setReadFailed(true); });
    return () => { active = false; };
  }, [provider.id, provider.logoState, provider.logoVersion]);

  if (dataUrl && !readFailed) {
    return (
      <span className={`provider-logo provider-logo--${size}`}>
        <img alt={`${provider.name} Logo`} src={dataUrl} />
      </span>
    );
  }

  const loading = provider.logoState === "Loading" && Boolean(provider.websiteUrl.trim());
  const label = loading ? "正在获取官网图标" : "未获取到官网图标";
  return (
    <span aria-label={label} className={`provider-logo provider-logo--${size}`} role="img" title={label}>
      <span aria-hidden="true" className="provider-logo__globe" />
      {loading && <i aria-hidden="true" className="provider-logo__loading-dot" />}
    </span>
  );
}
