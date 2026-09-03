import { render, screen } from "@testing-library/react";
import { ProviderLogo } from "./ProviderLogo";
import type { ProviderSummary } from "../../lib/contracts";

const { readProviderLogo } = vi.hoisted(() => ({ readProviderLogo: vi.fn() }));

vi.mock("../../lib/commands", () => ({
  commands: { readProviderLogo },
}));

function provider(overrides: Partial<ProviderSummary> = {}): ProviderSummary {
  return {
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
    ...overrides,
  };
}

describe("ProviderLogo", () => {
  beforeEach(() => readProviderLogo.mockReset());

  it("shows the neutral website logo and loading dot while fetching", () => {
    render(<ProviderLogo provider={provider({ logoState: "Loading" })} size="list" />);

    expect(screen.getByRole("img", { name: "正在获取官网图标" })).toBeVisible();
    expect(document.querySelector(".provider-logo__loading-dot")).toBeInTheDocument();
  });

  it("reads a cached image and replaces the placeholder", async () => {
    readProviderLogo.mockResolvedValue({ mimeType: "image/png", dataBase64: "aWNvbg==" });
    render(<ProviderLogo provider={provider({ logoState: "Cached", logoVersion: "v1" })} size="overview" />);

    expect(await screen.findByAltText("AnyRouter Logo")).toHaveAttribute(
      "src",
      "data:image/png;base64,aWNvbg==",
    );
  });

  it("does not show a loading dot without a website or after failure", () => {
    const view = render(<ProviderLogo provider={provider({ websiteUrl: "", logoState: "Loading" })} size="list" />);
    expect(document.querySelector(".provider-logo__loading-dot")).not.toBeInTheDocument();

    view.rerender(<ProviderLogo provider={provider({ logoState: "Failed" })} size="list" />);
    expect(screen.getByRole("img", { name: "未获取到官网图标" })).toBeVisible();
    expect(document.querySelector(".provider-logo__loading-dot")).not.toBeInTheDocument();
  });
});
