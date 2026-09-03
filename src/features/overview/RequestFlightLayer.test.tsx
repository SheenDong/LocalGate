import { act, render, waitFor } from "@testing-library/react";
import { RequestFlightLayer } from "./RequestFlightLayer";
import type { RequestFlightState } from "./requestLifecycle";
import type { TopologyAnchorElements } from "./topologyGeometry";

function rect(left: number, top: number, width: number, height: number): DOMRect {
  return {
    x: left,
    y: top,
    left,
    top,
    width,
    height,
    right: left + width,
    bottom: top + height,
    toJSON: () => ({}),
  } as DOMRect;
}

function element(bounds: DOMRect): HTMLElement {
  const node = document.createElement("div");
  node.getBoundingClientRect = () => bounds;
  return node;
}

function flight(overrides: Partial<RequestFlightState> = {}): RequestFlightState {
  return {
    sequence: 1,
    occurredAt: "1723600000000",
    requestId: "request-1",
    phase: "request_started",
    client: "Codex",
    protocol: "openai",
    model: "gpt-5.6-sol",
    ...overrides,
  };
}

interface FakeAnimation {
  cancel: ReturnType<typeof vi.fn>;
  currentTime: number | null;
  effect: {
    updateTiming: ReturnType<typeof vi.fn>;
  };
  play: ReturnType<typeof vi.fn>;
}

let resizeCallback: ResizeObserverCallback | undefined;
let reducedMotion = false;
let animations: FakeAnimation[];

function anchors(containerWidth = 900): TopologyAnchorElements {
  const protocolLeft = 100 + containerWidth * 0.47;
  return {
    container: element(rect(100, 50, containerWidth, 420)),
    clients: new Map([["Codex", element(rect(140, 140, 200, 80))]]),
    protocols: {
      openai: element(rect(protocolLeft, 160, 46, 46)),
      anthropic: element(rect(protocolLeft, 250, 46, 46)),
    },
    egress: element(rect(680, 190, 20, 20)),
    providers: new Map([["provider-anyrouter", element(rect(820, 140, 180, 80))]]),
  };
}

describe("RequestFlightLayer", () => {
  beforeEach(() => {
    animations = [];
    resizeCallback = undefined;
    reducedMotion = false;
    vi.stubGlobal("ResizeObserver", class {
      constructor(callback: ResizeObserverCallback) {
        resizeCallback = callback;
      }
      observe() {}
      disconnect() {}
      unobserve() {}
    });
    vi.stubGlobal("matchMedia", vi.fn().mockImplementation(() => ({
      matches: reducedMotion,
      media: "(prefers-reduced-motion: reduce)",
      onchange: null,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })));
    const animate = vi.fn().mockImplementation(() => {
      const animation: FakeAnimation = {
        cancel: vi.fn(),
        currentTime: 0,
        effect: { updateTiming: vi.fn() },
        play: vi.fn(),
      };
      animations.push(animation);
      return animation as unknown as Animation;
    });
    Object.defineProperty(Element.prototype, "animate", {
      configurable: true,
      value: animate,
    });
  });

  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
    delete (Element.prototype as Partial<Element>).animate;
  });

  it("renders four comet particles and creates one stable ingress animation set", async () => {
    const source = anchors();
    const { container, rerender } = render(
      <RequestFlightLayer flights={[flight()]} getAnchors={() => source} />,
    );

    await waitFor(() => {
      expect(container.querySelectorAll('[data-segment="ingress"] .request-flight__particle')).toHaveLength(4);
      expect(animations).toHaveLength(4);
    });
    const ingressAnimations = [...animations];

    rerender(
      <RequestFlightLayer
        flights={[flight({ phase: "route_selected", sequence: 2, providerId: "provider-anyrouter" })]}
        getAnchors={() => source}
      />,
    );

    await waitFor(() => {
      expect(container.querySelectorAll('[data-segment="egress"] .request-flight__particle')).toHaveLength(4);
      expect(animations).toHaveLength(8);
    });
    ingressAnimations.forEach((animation) => expect(animation.cancel).not.toHaveBeenCalled());
  });

  it("finishes existing particle handles without restarting them", async () => {
    const source = anchors();
    const { rerender } = render(
      <RequestFlightLayer flights={[flight()]} getAnchors={() => source} />,
    );
    await waitFor(() => expect(animations).toHaveLength(4));
    const ingressAnimations = [...animations];

    rerender(
      <RequestFlightLayer
        flights={[flight({ phase: "request_finished", exiting: true })]}
        getAnchors={() => source}
      />,
    );

    await waitFor(() => {
      ingressAnimations.forEach((animation) => {
        expect(animation.effect.updateTiming).toHaveBeenCalled();
        expect(animation.cancel).not.toHaveBeenCalled();
      });
    });
    expect(animations).toHaveLength(4);
  });

  it("preserves normalized animation progress when geometry changes", async () => {
    let source = anchors();
    render(<RequestFlightLayer flights={[flight()]} getAnchors={() => source} />);
    await waitFor(() => expect(animations).toHaveLength(4));
    animations[0].currentTime = 550;

    source = anchors(760);
    act(() => resizeCallback?.([], {} as ResizeObserver));

    await waitFor(() => expect(animations).toHaveLength(8));
    expect(animations[4].currentTime).toBe(550);
  });

  it("keeps static tracks and does not start particle animations for reduced motion", async () => {
    reducedMotion = true;
    const source = anchors();
    const { container } = render(
      <RequestFlightLayer flights={[flight()]} getAnchors={() => source} />,
    );

    await waitFor(() => expect(container.querySelector(".request-flight__track")).toBeInTheDocument());
    expect(animations).toHaveLength(0);
  });
});
