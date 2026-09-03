import { act, renderHook, waitFor } from "@testing-library/react";
import { useProviderCatalog } from "./useProviderCatalog";
import type { ProviderSummary } from "../../lib/contracts";

const { listProviders, listen, unlisten } = vi.hoisted(() => ({
  listProviders: vi.fn(),
  listen: vi.fn(),
  unlisten: vi.fn(),
}));

vi.mock("../../lib/commands", () => ({ commands: { listProviders } }));
vi.mock("@tauri-apps/api/event", () => ({ listen }));

const provider: ProviderSummary = {
  id: "provider-anyrouter",
  name: "AnyRouter",
  enabled: true,
  hasApiKey: true,
  protocols: ["OpenAi"],
  health: "Unknown",
  models: [],
  validationModels: [],
  endpoints: [{ protocol: "OpenAi", baseUrl: "https://api.example.com", priority: 1, enabled: true }],
  websiteUrl: "https://anyrouter.example",
  baseUrl: "",
  fullUrl: false,
  useSystemProxy: false,
  logoState: "Missing",
  logoVersion: null,
  capabilityValidations: [],
  missingCapabilities: [],
};

describe("useProviderCatalog", () => {
  beforeEach(() => {
    listProviders.mockReset().mockResolvedValue([provider]);
    unlisten.mockReset();
    listen.mockReset();
  });

  it("subscribes before loading, applies logo events, and cleans up", async () => {
    let eventHandler: ((event: { payload: unknown }) => void) | undefined;
    listen.mockImplementation(async (_event, handler) => {
      eventHandler = handler;
      return unlisten;
    });
    const hook = renderHook(() => useProviderCatalog());

    await waitFor(() => expect(hook.result.current.providers).toHaveLength(1));
    expect(listen.mock.invocationCallOrder[0]).toBeLessThan(listProviders.mock.invocationCallOrder[0]);
    act(() => eventHandler?.({
      payload: { providerId: provider.id, logoState: "Cached", logoVersion: "v2" },
    }));
    expect(hook.result.current.providers[0]).toMatchObject({ logoState: "Cached", logoVersion: "v2" });

    hook.unmount();
    expect(unlisten).toHaveBeenCalledTimes(1);
  });
});
