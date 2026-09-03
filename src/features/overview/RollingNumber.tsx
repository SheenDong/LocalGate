import { useLayoutEffect, useMemo, useRef } from "react";
import type { JSX } from "react";

export interface RollingNumberProps {
  value: string;
  ariaLabel: string;
  integerSlots: number;
  directionValue?: number;
}

interface RollingSlot {
  key: string;
  character: string;
  digit: number | null;
}

interface DigitReelProps {
  digit: number;
  direction: -1 | 0 | 1;
  slotKey: string;
}

const DIGITS_PER_CYCLE = 10;
const MIDDLE_CYCLE = 2;
const CYCLE_COUNT = 5;
const MOTION_QUERY = "(prefers-reduced-motion: reduce)";

function middleIndex(digit: number): number {
  return MIDDLE_CYCLE * DIGITS_PER_CYCLE + digit;
}

function translate(index: number, height: number): string {
  return `translateY(${-index * height}px)`;
}

function transformOffset(transform: string): number | null {
  if (!transform || transform === "none") return null;

  const matrix3d = transform.match(/^matrix3d\(([^)]+)\)$/);
  if (matrix3d) {
    const values = matrix3d[1].split(",").map(Number);
    return Number.isFinite(values[13]) ? values[13] : null;
  }

  const matrix = transform.match(/^matrix\(([^)]+)\)$/);
  if (matrix) {
    const values = matrix[1].split(",").map(Number);
    return Number.isFinite(values[5]) ? values[5] : null;
  }

  const translated = transform.match(/translateY\((-?[\d.]+)px\)/);
  return translated ? Number(translated[1]) : null;
}

function equivalentMiddleIndex(index: number): number {
  const cycleOffset = ((index % DIGITS_PER_CYCLE) + DIGITS_PER_CYCLE) % DIGITS_PER_CYCLE;
  return MIDDLE_CYCLE * DIGITS_PER_CYCLE + cycleOffset;
}

function targetIndex(currentIndex: number, digit: number, direction: -1 | 0 | 1): number {
  const base = middleIndex(digit);
  if (direction < 0) {
    return base - Math.ceil((base - currentIndex) / DIGITS_PER_CYCLE) * DIGITS_PER_CYCLE;
  }
  if (direction > 0) {
    return base + Math.ceil((currentIndex - base) / DIGITS_PER_CYCLE) * DIGITS_PER_CYCLE;
  }
  return base;
}

function prefersReducedMotion(): boolean {
  return typeof window !== "undefined"
    && typeof window.matchMedia === "function"
    && window.matchMedia(MOTION_QUERY).matches;
}

function animationTiming(reel: HTMLElement, stepCount: number): KeyframeAnimationOptions {
  const styles = getComputedStyle(reel);
  const readToken = typeof styles.getPropertyValue === "function"
    ? (name: string) => styles.getPropertyValue(name).trim()
    : () => "";
  const baseDurationToken = Number.parseFloat(readToken("--lg-hud-update-duration"));
  const stepDurationToken = Number.parseFloat(readToken("--lg-hud-digit-step-duration"));
  const maximumDurationToken = Number.parseFloat(readToken("--lg-hud-digit-roll-max-duration"));
  const baseDuration = Number.isFinite(baseDurationToken) ? baseDurationToken : 480;
  const stepDuration = Number.isFinite(stepDurationToken) ? stepDurationToken : 100;
  const maximumDuration = Number.isFinite(maximumDurationToken) ? maximumDurationToken : 900;
  const multiStep = stepCount > 1;
  const duration = multiStep
    ? Math.min(Math.max(maximumDuration, baseDuration), Math.max(baseDuration, stepCount * stepDuration))
    : baseDuration;
  return {
    duration,
    easing: multiStep
      ? readToken("--lg-hud-digit-roll-easing") || "linear"
      : readToken("--lg-hud-update-easing") || "ease-out",
    fill: "forwards",
  };
}

function DigitReel({ digit, direction, slotKey }: DigitReelProps) {
  const reelRef = useRef<HTMLSpanElement>(null);
  const activeAnimationRef = useRef<Animation | null>(null);
  const currentIndexRef = useRef(middleIndex(digit));
  const targetDigitRef = useRef(digit);

  useLayoutEffect(() => {
    const reel = reelRef.current;
    if (!reel || digit === targetDigitRef.current) return;

    const height = reel.parentElement?.getBoundingClientRect().height ?? 0;
    if (height <= 0) {
      targetDigitRef.current = digit;
      currentIndexRef.current = middleIndex(digit);
      return;
    }

    let currentIndex = currentIndexRef.current;
    const interrupted = activeAnimationRef.current;
    if (interrupted) {
      interrupted.commitStyles();
      interrupted.cancel();
      activeAnimationRef.current = null;

      const offset = transformOffset(getComputedStyle(reel).transform);
      if (offset != null) currentIndex = -offset / height;
      currentIndex = equivalentMiddleIndex(currentIndex);
      reel.style.transform = translate(currentIndex, height);
    }

    targetDigitRef.current = digit;
    if (prefersReducedMotion()) {
      currentIndexRef.current = middleIndex(digit);
      reel.style.transform = translate(currentIndexRef.current, height);
      return;
    }

    const nextIndex = targetIndex(currentIndex, digit, direction);
    const stepCount = Math.abs(nextIndex - currentIndex);
    const animation = reel.animate(
      [
        { transform: translate(currentIndex, height) },
        { transform: translate(nextIndex, height) },
      ],
      animationTiming(reel, stepCount),
    );
    activeAnimationRef.current = animation;
    currentIndexRef.current = nextIndex;

    void animation.finished.then(() => {
      if (activeAnimationRef.current !== animation) return;
      activeAnimationRef.current = null;
      currentIndexRef.current = middleIndex(digit);
      reel.style.transform = translate(currentIndexRef.current, height);
      animation.cancel();
    }).catch(() => undefined);
  }, [digit, direction]);

  useLayoutEffect(() => () => {
    const animation = activeAnimationRef.current;
    activeAnimationRef.current = null;
    animation?.cancel();
  }, []);

  const repeatedDigits = useMemo(
    () => Array.from({ length: CYCLE_COUNT * DIGITS_PER_CYCLE }, (_, index) => index % 10),
    [],
  );

  return (
    <span
      className="rolling-number__digit-slot"
      data-digit-slot={slotKey}
    >
      <span
        className="rolling-number__digit-reel"
        ref={reelRef}
        data-digit-reel
        data-slot-key={slotKey}
        style={{
          transform: `translateY(-${middleIndex(digit) / CYCLE_COUNT * 10}%)`,
        }}
      >
        {repeatedDigits.map((character, index) => (
          <span className="rolling-number__reel-digit" key={index}>
            {character}
          </span>
        ))}
      </span>
    </span>
  );
}

function slotsFor(value: string, integerSlots: number): RollingSlot[] {
  if (value === "--") {
    return value.split("").map((character, index) => ({
      key: `unknown:${index}`,
      character,
      digit: null,
    }));
  }

  const [integer, fraction] = value.split(".");
  const slotCount = Math.max(Math.max(0, integerSlots), integer.length);
  const slots: RollingSlot[] = [];

  for (let index = slotCount - 1; index >= integer.length; index -= 1) {
    slots.push({ key: `integer:-${index + 1}`, character: " ", digit: null });
  }
  for (let index = 0; index < integer.length; index += 1) {
    const place = integer.length - index;
    const character = integer[index];
    slots.push({ key: `integer:-${place}`, character, digit: Number(character) });
  }
  if (fraction != null) {
    slots.push({ key: "decimal", character: ".", digit: null });
    for (let index = 0; index < fraction.length; index += 1) {
      const character = fraction[index];
      slots.push({ key: `fraction:${index}`, character, digit: Number(character) });
    }
  }

  return slots;
}

export function RollingNumber({
  value,
  ariaLabel,
  integerSlots,
  directionValue,
}: RollingNumberProps): JSX.Element {
  const parsedValue = Number(value);
  const comparableValue = directionValue
    ?? (Number.isFinite(parsedValue) ? parsedValue : undefined);
  const previousDirectionValueRef = useRef(comparableValue);
  const direction = comparableValue == null || previousDirectionValueRef.current == null
    ? 0
    : comparableValue > previousDirectionValueRef.current
      ? 1
      : comparableValue < previousDirectionValueRef.current
        ? -1
        : 0;
  previousDirectionValueRef.current = comparableValue;

  const slots = slotsFor(value, integerSlots);
  const reducedMotion = prefersReducedMotion();

  return (
    <span className="rolling-number" data-display-value={value}>
      <span className="rolling-number__accessible">{ariaLabel}</span>
      <span
        className="rolling-number__visual"
        key={reducedMotion ? value : "animated"}
        aria-hidden="true"
        data-rolling-number-track
      >
        {slots.map((slot) => slot.digit == null
          ? (
              <span
                key={slot.key}
                className={`rolling-number__static-slot${slot.character === " " ? " is-placeholder" : ""}`}
                data-static-slot={slot.key}
              >
                {slot.character}
              </span>
            )
          : (
              <DigitReel
                key={slot.key}
                digit={slot.digit}
                direction={direction}
                slotKey={slot.key}
              />
            ))}
      </span>
    </span>
  );
}
