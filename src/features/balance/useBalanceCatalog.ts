import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import { commands } from "../../lib/commands";
import type { BalanceState } from "../../lib/contracts";

export interface BalanceCatalog {
  states: Record<string, BalanceState>;
  loading: boolean;
  error: string;
  query: (providerId: string) => Promise<BalanceState>;
}

export function mergeBalanceState(
  current: Record<string, BalanceState>,
  incoming: BalanceState,
): Record<string, BalanceState> {
  const previous = current[incoming.providerId];
  if (previous && previous.version > incoming.version) return current;
  return { ...current, [incoming.providerId]: incoming };
}

export function useBalanceCatalog(): BalanceCatalog {
  const [states, setStates] = useState<Record<string, BalanceState>>({});
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    void (async () => {
      try {
        unlisten = await listen<BalanceState>("provider-balance-updated", ({ payload }) => {
          if (!cancelled) setStates((current) => mergeBalanceState(current, payload));
        });
      } catch {
        if (!cancelled) setError("余额实时更新暂不可用");
      }
      if (cancelled) {
        unlisten?.();
        return;
      }
      try {
        const snapshot = await commands.listBalanceStates();
        if (!cancelled) setStates((current) => snapshot.reduce(mergeBalanceState, current));
      } catch (reason) {
        if (!cancelled) setError(reason instanceof Error ? reason.message : String(reason));
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  const query = useCallback(async (providerId: string) => {
    try {
      const state = await commands.queryBalance(providerId);
      setStates((current) => mergeBalanceState(current, state));
      return state;
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
      throw reason;
    }
  }, []);

  return { states, loading, error, query };
}
