import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState, type Dispatch, type SetStateAction } from "react";
import { commands } from "../../lib/commands";
import type { ProviderLogoUpdated, ProviderSummary } from "../../lib/contracts";

export interface ProviderCatalog {
  providers: ProviderSummary[];
  setProviders: Dispatch<SetStateAction<ProviderSummary[]>>;
  loading: boolean;
  error: string;
  reload: () => Promise<void>;
}

export function useProviderCatalog(): ProviderCatalog {
  const [providers, setProviders] = useState<ProviderSummary[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");

  const reload = useCallback(async () => {
    setLoading(true);
    try {
      setProviders(await commands.listProviders());
      setError("");
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    void (async () => {
      try {
        unlisten = await listen<ProviderLogoUpdated>("provider-logo-updated", ({ payload }) => {
          if (cancelled) return;
          setProviders((current) => current.map((provider) => provider.id === payload.providerId
            ? { ...provider, logoState: payload.logoState, logoVersion: payload.logoVersion }
            : provider));
        });
      } catch {
        if (!cancelled) setError("供应商图标实时更新暂不可用");
      }
      if (cancelled) {
        unlisten?.();
        return;
      }
      await reload();
    })();
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [reload]);

  return { providers, setProviders, loading, error, reload };
}
