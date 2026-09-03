import { act, renderHook, waitFor } from "@testing-library/react";
import type { BalanceState } from "../../lib/contracts";
import { useBalanceCatalog } from "./useBalanceCatalog";

const { listBalanceStates, queryBalance, listen, unlisten } = vi.hoisted(() => ({
  listBalanceStates: vi.fn(),
  queryBalance: vi.fn(),
  listen: vi.fn(),
  unlisten: vi.fn(),
}));

vi.mock("../../lib/commands", () => ({ commands: { listBalanceStates, queryBalance } }));
vi.mock("@tauri-apps/api/event", () => ({ listen }));

const success = (version: number, amount: string): BalanceState => ({
  providerId: "provider-1",
  version,
  status: "success",
  amount,
  unit: "USD",
  queriedAt: 100,
  error: null,
});

describe("useBalanceCatalog", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    listen.mockResolvedValue(unlisten);
    listBalanceStates.mockResolvedValue([]);
  });

  it("先注册事件并阻止旧快照覆盖新事件", async () => {
    let eventHandler: ((event: { payload: BalanceState }) => void) | undefined;
    listen.mockImplementation(async (_name, handler) => {
      eventHandler = handler;
      return unlisten;
    });
    listBalanceStates.mockImplementation(async () => {
      act(() => eventHandler?.({ payload: success(2, "20") }));
      return [success(1, "10")];
    });

    const hook = renderHook(() => useBalanceCatalog());

    await waitFor(() => expect(hook.result.current.states["provider-1"]?.amount).toBe("20"));
    expect(listen.mock.invocationCallOrder[0]).toBeLessThan(listBalanceStates.mock.invocationCallOrder[0]);
    hook.unmount();
    expect(unlisten).toHaveBeenCalledTimes(1);
  });

  it("手动查询结果也按版本合并", async () => {
    queryBalance.mockResolvedValue(success(3, "30"));
    const hook = renderHook(() => useBalanceCatalog());
    await waitFor(() => expect(hook.result.current.loading).toBe(false));

    await act(() => hook.result.current.query("provider-1"));

    expect(hook.result.current.states["provider-1"]?.amount).toBe("30");
  });
});
