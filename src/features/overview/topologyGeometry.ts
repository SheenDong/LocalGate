import type { RequestFlightState } from "./requestLifecycle";

export interface Point {
  x: number;
  y: number;
}

export type Edge = "left" | "right" | "center";

export interface FlightGeometry {
  start: Point;
  end: Point;
  path: string;
}

export interface MeasuredFlightGeometry {
  ingress?: FlightGeometry;
  egress?: FlightGeometry;
}

export interface TopologyAnchorElements {
  container: HTMLElement | null;
  clients: ReadonlyMap<string, HTMLElement>;
  protocols: Readonly<Record<"openai" | "anthropic", HTMLElement | null>>;
  egress: HTMLElement | null;
  providers: ReadonlyMap<string, HTMLElement>;
}

export function pointOnEdge(container: DOMRect, node: DOMRect, edge: Edge): Point {
  const x = edge === "left"
    ? node.left
    : edge === "right"
      ? node.right
      : node.left + node.width / 2;
  return {
    x: x - container.left,
    y: node.top + node.height / 2 - container.top,
  };
}

export function cubicPath(start: Point, end: Point): string {
  const distance = Math.max(72, Math.abs(end.x - start.x) * 0.42);
  return `M ${start.x} ${start.y} C ${start.x + distance} ${start.y} ${end.x - distance} ${end.y} ${end.x} ${end.y}`;
}

export function sampleCubicPath(
  start: Point,
  end: Point,
  sampleCount = 96,
): Point[] {
  const count = Math.max(2, Math.floor(sampleCount));
  const distance = Math.max(72, Math.abs(end.x - start.x) * 0.42);
  const control1 = { x: start.x + distance, y: start.y };
  const control2 = { x: end.x - distance, y: end.y };

  return Array.from({ length: count }, (_, index) => {
    const t = index / (count - 1);
    const inverse = 1 - t;
    return {
      x: (inverse ** 3 * start.x)
        + (3 * inverse ** 2 * t * control1.x)
        + (3 * inverse * t ** 2 * control2.x)
        + (t ** 3 * end.x),
      y: (inverse ** 3 * start.y)
        + (3 * inverse ** 2 * t * control1.y)
        + (3 * inverse * t ** 2 * control2.y)
        + (t ** 3 * end.y),
    };
  });
}

export function measureSegment(
  container: DOMRect,
  startNode: DOMRect,
  startEdge: Edge,
  endNode: DOMRect,
  endEdge: Edge,
): FlightGeometry {
  const start = pointOnEdge(container, startNode, startEdge);
  const end = pointOnEdge(container, endNode, endEdge);
  return { start, end, path: cubicPath(start, end) };
}

export function measureFlightGeometry(
  anchors: TopologyAnchorElements,
  flight: RequestFlightState,
): MeasuredFlightGeometry {
  const container = anchors.container;
  if (!container) return {};

  const containerRect = container.getBoundingClientRect();
  const client = flight.client ? anchors.clients.get(flight.client) : undefined;
  const protocol = anchors.protocols[flight.protocol];
  const provider = flight.providerId ? anchors.providers.get(flight.providerId) : undefined;

  return {
    ingress: client && protocol
      ? measureSegment(
          containerRect,
          client.getBoundingClientRect(),
          "right",
          protocol.getBoundingClientRect(),
          "center",
        )
      : undefined,
    egress: flight.providerId && anchors.egress && provider
      ? measureSegment(
          containerRect,
          anchors.egress.getBoundingClientRect(),
          "center",
          provider.getBoundingClientRect(),
          "left",
        )
      : undefined,
  };
}
