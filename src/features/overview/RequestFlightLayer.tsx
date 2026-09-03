import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { RequestFlightState } from "./requestLifecycle";
import {
  measureFlightGeometry,
  sampleCubicPath,
  type FlightGeometry,
  type MeasuredFlightGeometry,
  type Point,
  type TopologyAnchorElements,
} from "./topologyGeometry";

interface RequestFlightLayerProps {
  flights: RequestFlightState[];
  getAnchors(): TopologyAnchorElements;
}

interface LayerGeometry {
  width: number;
  height: number;
  flights: Record<string, MeasuredFlightGeometry>;
}

interface SegmentDescriptor {
  key: string;
  requestId: string;
  protocol: RequestFlightState["protocol"];
  segment: "ingress" | "egress";
  exiting: boolean;
  geometry: FlightGeometry;
}

interface SegmentAnimationHandle {
  animations: Animation[];
  duration: number;
  finishing: boolean;
  path: string;
}

const emptyGeometry: LayerGeometry = { width: 0, height: 0, flights: {} };
const particleLags = [0, 0.025, 0.048, 0.068] as const;
const particleClasses = ["core", "tail-1", "tail-2", "tail-3"] as const;

function durationToken(name: string, fallback: number) {
  const raw = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  if (!raw) return fallback;
  const milliseconds = raw.endsWith("ms")
    ? Number.parseFloat(raw)
    : raw.endsWith("s")
      ? Number.parseFloat(raw) * 1000
      : Number.NaN;
  return Number.isFinite(milliseconds) ? milliseconds : fallback;
}

function pointAtProgress(points: Point[], progress: number) {
  const bounded = Math.max(0, Math.min(1, progress));
  const index = bounded * (points.length - 1);
  const lower = Math.floor(index);
  const upper = Math.min(points.length - 1, Math.ceil(index));
  const ratio = index - lower;
  return {
    x: points[lower].x + (points[upper].x - points[lower].x) * ratio,
    y: points[lower].y + (points[upper].y - points[lower].y) * ratio,
  };
}

function particleFrames(geometry: FlightGeometry, lag: number): Keyframe[] {
  const points = sampleCubicPath(geometry.start, geometry.end);
  return points.map((_, index) => {
    const progress = index / (points.length - 1);
    const point = pointAtProgress(points, progress - lag);
    return {
      offset: progress,
      opacity: progress < lag ? 0 : 1,
      transform: `translate(${point.x.toFixed(2)}px, ${point.y.toFixed(2)}px)`,
    };
  });
}

function normalizedProgress(handle: SegmentAnimationHandle) {
  const currentTime = handle.animations[0]?.currentTime;
  if (typeof currentTime !== "number" || handle.duration <= 0) return 0;
  return (currentTime % handle.duration) / handle.duration;
}

function startAnimations(
  particles: SVGElement[],
  geometry: FlightGeometry,
  duration: number,
  progress: number,
) {
  return particles.map((particle, index) => {
    const animation = particle.animate(particleFrames(geometry, particleLags[index]), {
      duration,
      easing: "linear",
      fill: "both",
      iterations: Infinity,
    });
    animation.currentTime = progress * duration;
    return animation;
  });
}

function finishAnimations(handle: SegmentAnimationHandle, exitHold: number) {
  if (handle.finishing) return;
  const progress = normalizedProgress(handle);
  const remaining = Math.max(1, (1 - progress) * handle.duration);
  const playbackRate = remaining / Math.min(exitHold, remaining);
  const iteration = Math.floor((Number(handle.animations[0]?.currentTime) || 0) / handle.duration);
  handle.animations.forEach((animation) => {
    animation.effect?.updateTiming({ iterations: iteration + 1 });
    animation.playbackRate = playbackRate;
    animation.play();
  });
  handle.finishing = true;
}

function FlightSegment({ descriptor }: { descriptor: SegmentDescriptor }) {
  return (
    <g className="request-flight__segment" data-segment={descriptor.segment}>
      <path className="request-flight__track" d={descriptor.geometry.path} />
      {particleClasses.map((className, index) => (
        <g
          className={`request-flight__particle request-flight__particle--${className}`}
          data-animation-key={descriptor.key}
          data-particle-index={index}
          key={className}
        >
          <circle cx="0" cy="0" />
        </g>
      ))}
    </g>
  );
}

export function RequestFlightLayer({ flights, getAnchors }: RequestFlightLayerProps) {
  const [geometry, setGeometry] = useState<LayerGeometry>(emptyGeometry);
  const animationHandles = useRef(new Map<string, SegmentAnimationHandle>());
  const svgRef = useRef<SVGSVGElement>(null);

  useLayoutEffect(() => {
    const update = () => {
      const anchors = getAnchors();
      const container = anchors.container;
      if (!container) {
        setGeometry(emptyGeometry);
        return;
      }
      const bounds = container.getBoundingClientRect();
      setGeometry({
        width: bounds.width,
        height: bounds.height,
        flights: Object.fromEntries(flights.map((flight) => [
          flight.requestId,
          measureFlightGeometry(anchors, flight),
        ])),
      });
    };

    update();
    const anchors = getAnchors();
    const observed = new Set<HTMLElement>();
    const observe = (element: HTMLElement | null | undefined) => {
      if (element) observed.add(element);
    };
    observe(anchors.container);
    anchors.clients.forEach(observe);
    observe(anchors.protocols.openai);
    observe(anchors.protocols.anthropic);
    observe(anchors.egress);
    anchors.providers.forEach(observe);

    const observer = typeof ResizeObserver === "undefined" ? undefined : new ResizeObserver(update);
    observed.forEach((element) => observer?.observe(element));
    window.addEventListener("resize", update);
    return () => {
      observer?.disconnect();
      window.removeEventListener("resize", update);
    };
  }, [flights, getAnchors]);

  const segments = useMemo(() => flights.flatMap((flight): SegmentDescriptor[] => {
    const measured = geometry.flights[flight.requestId];
    if (!measured) return [];
    const common = {
      requestId: flight.requestId,
      protocol: flight.protocol,
      exiting: flight.exiting === true,
    };
    return [
      ...(measured.ingress ? [{
        ...common,
        key: `${flight.requestId}:ingress`,
        segment: "ingress" as const,
        geometry: measured.ingress,
      }] : []),
      ...(measured.egress ? [{
        ...common,
        key: `${flight.requestId}:egress`,
        segment: "egress" as const,
        geometry: measured.egress,
      }] : []),
    ];
  }), [flights, geometry.flights]);

  useLayoutEffect(() => {
    const layer = svgRef.current;
    if (!layer) return;
    const reducedMotion = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
    const currentKeys = new Set(segments.map((segment) => segment.key));

    animationHandles.current.forEach((handle, key) => {
      if (currentKeys.has(key)) return;
      handle.animations.forEach((animation) => animation.cancel());
      animationHandles.current.delete(key);
    });

    if (reducedMotion) {
      animationHandles.current.forEach((handle) => handle.animations.forEach((animation) => animation.cancel()));
      animationHandles.current.clear();
      return;
    }
    if (typeof Element.prototype.animate !== "function") return;

    const duration = durationToken("--lg-flight-travel-duration", 1100);
    const exitHold = durationToken("--lg-flight-exit-hold", 500);
    segments.forEach((segment) => {
      const particles = Array.from(
        layer.querySelectorAll<SVGElement>(`[data-animation-key="${segment.key}"]`),
      );
      if (particles.length !== particleLags.length) return;
      const existing = animationHandles.current.get(segment.key);
      if (existing?.path === segment.geometry.path) {
        if (segment.exiting) finishAnimations(existing, exitHold);
        return;
      }

      const progress = existing ? normalizedProgress(existing) : 0;
      existing?.animations.forEach((animation) => animation.cancel());
      const handle: SegmentAnimationHandle = {
        animations: startAnimations(particles, segment.geometry, duration, progress),
        duration,
        finishing: false,
        path: segment.geometry.path,
      };
      animationHandles.current.set(segment.key, handle);
      if (segment.exiting) finishAnimations(handle, exitHold);
    });
  }, [segments]);

  useEffect(() => () => {
    animationHandles.current.forEach((handle) => handle.animations.forEach((animation) => animation.cancel()));
    animationHandles.current.clear();
  }, []);

  if (flights.length === 0 || geometry.width <= 0 || geometry.height <= 0) return null;

  const requests = new Map<string, SegmentDescriptor[]>();
  segments.forEach((segment) => {
    requests.set(segment.requestId, [...(requests.get(segment.requestId) ?? []), segment]);
  });

  return (
    <svg
      aria-hidden="true"
      className="request-flight-layer"
      preserveAspectRatio="none"
      ref={svgRef}
      viewBox={`0 0 ${geometry.width} ${geometry.height}`}
    >
      {[...requests.entries()].map(([requestId, requestSegments]) => {
        const first = requestSegments[0];
        return (
          <g
            className={`request-flight request-flight--${first.protocol}${first.exiting ? " is-exiting" : ""}`}
            data-request-id={requestId}
            key={requestId}
          >
            {requestSegments.map((segment) => <FlightSegment descriptor={segment} key={segment.key} />)}
          </g>
        );
      })}
    </svg>
  );
}
