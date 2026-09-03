import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { RollingNumber } from "./RollingNumber";

class ControlledAnimation {
  readonly commitStyles = vi.fn(() => {
    this.callOrder.push("commitStyles");
  });

  readonly cancel = vi.fn(() => {
    this.callOrder.push("cancel");
    this.rejectFinished(new DOMException("Animation cancelled", "AbortError"));
  });

  readonly finished: Promise<void>;

  private resolveFinished!: () => void;
  private rejectFinished!: (reason?: unknown) => void;

  constructor(private readonly callOrder: string[]) {
    this.finished = new Promise<void>((resolve, reject) => {
      this.resolveFinished = resolve;
      this.rejectFinished = reject;
    });
  }

  finish() {
    this.resolveFinished();
  }
}

interface AnimateCall {
  element: HTMLElement;
  keyframes: Keyframe[];
  options: KeyframeAnimationOptions;
  animation: ControlledAnimation;
}

const originalAnimate = HTMLElement.prototype.animate;
const originalGetComputedStyle = window.getComputedStyle;
let animateCalls: AnimateCall[];
let animations: ControlledAnimation[];
let callOrder: string[];

function translateY(keyframe: Keyframe): number {
  const transform = String(keyframe.transform);
  const match = transform.match(/translateY\((-?[\d.]+)px\)/);
  if (!match) throw new Error(`Expected translateY pixels, received ${transform}`);
  return Number(match[1]);
}

function setReducedMotion(matches: boolean) {
  vi.stubGlobal("matchMedia", vi.fn().mockImplementation(() => ({
    matches,
    media: "(prefers-reduced-motion: reduce)",
    onchange: null,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    addListener: vi.fn(),
    removeListener: vi.fn(),
    dispatchEvent: vi.fn(),
  })));
}

beforeEach(() => {
  animateCalls = [];
  animations = [];
  callOrder = [];
  setReducedMotion(false);

  Object.defineProperty(HTMLElement.prototype, "animate", {
    configurable: true,
    value(this: HTMLElement, keyframes: Keyframe[] | PropertyIndexedKeyframes, options?: number | KeyframeAnimationOptions) {
      const animation = new ControlledAnimation(callOrder);
      animations.push(animation);
      animateCalls.push({
        element: this,
        keyframes: keyframes as Keyframe[],
        options: options as KeyframeAnimationOptions,
        animation,
      });
      callOrder.push("animate");
      return animation as unknown as Animation;
    },
  });

  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    const height = this.hasAttribute("data-digit-reel") ? 500 : 10;
    return {
      x: 0,
      y: 0,
      width: 16,
      height,
      top: 0,
      right: 16,
      bottom: height,
      left: 0,
      toJSON: () => ({}),
    } as DOMRect;
  });
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  Object.defineProperty(HTMLElement.prototype, "animate", {
    configurable: true,
    value: originalAnimate,
  });
  Object.defineProperty(window, "getComputedStyle", {
    configurable: true,
    value: originalGetComputedStyle,
  });
});

describe("RollingNumber", () => {
  it("exposes the final value as real assistive text while keeping the visual track silent", () => {
    const { container } = render(
      <RollingNumber
        value="12.0"
        ariaLabel="服务商首响平均 12.0 秒"
        integerSlots={2}
        directionValue={12_000}
      />,
    );

    expect(screen.getByText("服务商首响平均 12.0 秒")).toHaveClass("rolling-number__accessible");
    expect(container.querySelector(".rolling-number")).not.toHaveAttribute("aria-label");
    expect(container.querySelector("[data-rolling-number-track]")).toHaveAttribute("aria-hidden", "true");
    expect(animateCalls).toHaveLength(0);
  });

  it("animates only the changed ones digit upward so the larger digit enters from below", () => {
    const view = render(
      <RollingNumber value="12.0" ariaLabel="12.0 秒" integerSlots={2} directionValue={12_000} />,
    );

    view.rerender(
      <RollingNumber value="13.0" ariaLabel="13.0 秒" integerSlots={2} directionValue={13_000} />,
    );

    expect(animateCalls).toHaveLength(1);
    expect(animateCalls[0].element).toHaveAttribute("data-slot-key", "integer:-1");
    expect(translateY(animateCalls[0].keyframes[0])).toBe(-220);
    expect(translateY(animateCalls[0].keyframes[1])).toBe(-230);
    expect(translateY(animateCalls[0].keyframes[1])).toBeLessThan(
      translateY(animateCalls[0].keyframes[0]),
    );
    expect(animateCalls[0].options).toMatchObject({ duration: 480, easing: "ease-out" });
  });

  it("slows multi-step decreases so every intermediate digit remains visible", () => {
    const view = render(
      <RollingNumber value="9" ariaLabel="9" integerSlots={1} directionValue={9} />,
    );

    view.rerender(
      <RollingNumber value="1" ariaLabel="1" integerSlots={1} directionValue={1} />,
    );

    expect(animateCalls).toHaveLength(1);
    expect(translateY(animateCalls[0].keyframes[0])).toBe(-290);
    expect(translateY(animateCalls[0].keyframes[1])).toBe(-210);
    expect(animateCalls[0].options).toMatchObject({ duration: 800, easing: "linear" });
  });

  it("reverses the changed digit reel when the overall value decreases", async () => {
    const view = render(
      <RollingNumber value="12.0" ariaLabel="12.0 秒" integerSlots={2} directionValue={12_000} />,
    );
    view.rerender(
      <RollingNumber value="13.0" ariaLabel="13.0 秒" integerSlots={2} directionValue={13_000} />,
    );

    await act(async () => {
      animations[0].finish();
      await animations[0].finished;
    });
    expect(animations[0].cancel).toHaveBeenCalledOnce();
    animateCalls = [];

    view.rerender(
      <RollingNumber value="11.0" ariaLabel="11.0 秒" integerSlots={2} directionValue={11_000} />,
    );

    expect(animateCalls).toHaveLength(1);
    expect(translateY(animateCalls[0].keyframes[1])).toBeGreaterThan(
      translateY(animateCalls[0].keyframes[0]),
    );
  });

  it("uses the formatted value direction across a digit wrap when directionValue is omitted", () => {
    const view = render(
      <RollingNumber value="19.0" ariaLabel="19.0 秒" integerSlots={2} />,
    );

    view.rerender(
      <RollingNumber value="20.0" ariaLabel="20.0 秒" integerSlots={2} />,
    );

    expect(animateCalls).toHaveLength(2);
    for (const call of animateCalls) {
      expect(translateY(call.keyframes[1])).toBeLessThan(translateY(call.keyframes[0]));
    }
  });

  it("commits and cancels an in-flight reel before continuing toward the latest digit", () => {
    const view = render(
      <RollingNumber value="9.0" ariaLabel="9.0 秒" integerSlots={2} directionValue={9_000} />,
    );
    view.rerender(
      <RollingNumber value="10.0" ariaLabel="10.0 秒" integerSlots={2} directionValue={10_000} />,
    );
    const interrupted = animations[0];

    Object.defineProperty(window, "getComputedStyle", {
      configurable: true,
      value: vi.fn().mockReturnValue({ transform: "matrix(1, 0, 0, 1, 0, -298)" }),
    });

    view.rerender(
      <RollingNumber value="11.0" ariaLabel="11.0 秒" integerSlots={2} directionValue={11_000} />,
    );

    expect(interrupted.commitStyles).toHaveBeenCalledOnce();
    expect(interrupted.cancel).toHaveBeenCalledOnce();
    expect(callOrder).toEqual(["animate", "commitStyles", "cancel", "animate"]);
    expect(animateCalls).toHaveLength(2);
    expect(translateY(animateCalls[1].keyframes[0])).toBe(-298);
    expect(translateY(animateCalls[1].keyframes[1])).toBe(-310);
  });

  it("updates the accessible final value without displacement under reduced motion", () => {
    setReducedMotion(true);
    const view = render(
      <RollingNumber value="12.0" ariaLabel="12.0 秒" integerSlots={2} directionValue={12_000} />,
    );
    const previousTrack = view.container.querySelector("[data-rolling-number-track]");

    view.rerender(
      <RollingNumber value="13.0" ariaLabel="13.0 秒" integerSlots={2} directionValue={13_000} />,
    );

    expect(screen.getByText("13.0 秒")).toHaveClass("rolling-number__accessible");
    expect(view.container.querySelector("[data-rolling-number-track]")).not.toBe(previousTrack);
    expect(animateCalls).toHaveLength(0);
  });

  it("cancels an unfinished digit animation when the number unmounts", () => {
    const view = render(
      <RollingNumber value="12.0" ariaLabel="12.0 秒" integerSlots={2} directionValue={12_000} />,
    );
    view.rerender(
      <RollingNumber value="13.0" ariaLabel="13.0 秒" integerSlots={2} directionValue={13_000} />,
    );
    const unfinished = animations[0];

    view.unmount();

    expect(unfinished.cancel).toHaveBeenCalledOnce();
  });

  it("reads animation timing from the shared HUD tokens", () => {
    Object.defineProperty(window, "getComputedStyle", {
      configurable: true,
      value: vi.fn().mockReturnValue({
        transform: "none",
        getPropertyValue: (name: string) => name === "--lg-hud-update-duration"
          ? "520ms"
          : name === "--lg-hud-update-easing"
            ? "cubic-bezier(.22, 1, .36, 1)"
            : "",
      }),
    });
    const view = render(
      <RollingNumber value="12.0" ariaLabel="12.0 秒" integerSlots={2} directionValue={12_000} />,
    );

    view.rerender(
      <RollingNumber value="13.0" ariaLabel="13.0 秒" integerSlots={2} directionValue={13_000} />,
    );

    expect(animateCalls[0].options).toMatchObject({
      duration: 520,
      easing: "cubic-bezier(.22, 1, .36, 1)",
    });
  });
});
