import { useId, useState } from "react";

export interface SmoothAreaChartPoint {
  label: string;
  value: number;
}

export interface SmoothAreaChartProps {
  points: SmoothAreaChartPoint[];
  ariaLabel: string;
  valueLabel: (value: number) => string;
}

interface ChartPoint extends SmoothAreaChartPoint {
  x: number;
  y: number;
}

export function smoothPath(points: Array<{ x: number; y: number }>) {
  if (points.length === 0) return "";
  if (points.length === 1) return `M ${points[0].x} ${points[0].y}`;
  return points.slice(0, -1).reduce((path, point, index) => {
    const next = points[index + 1];
    const previous = points[index - 1] ?? point;
    const after = points[index + 2] ?? next;
    const c1x = point.x + (next.x - previous.x) / 6;
    const c1y = point.y + (next.y - previous.y) / 6;
    const c2x = next.x - (after.x - point.x) / 6;
    const c2y = next.y - (after.y - point.y) / 6;
    return `${path} C ${c1x} ${c1y}, ${c2x} ${c2y}, ${next.x} ${next.y}`;
  }, `M ${points[0].x} ${points[0].y}`);
}

function chartPoints(points: SmoothAreaChartPoint[]): ChartPoint[] {
  const max = Math.max(1, ...points.map((point) => Math.max(0, point.value)));
  const width = Math.max(1, points.length - 1);
  return points.map((point, index) => ({
    ...point,
    x: points.length === 1 ? 50 : 8 + (index / width) * 84,
    y: 74 - (Math.max(0, point.value) / max) * 56,
  }));
}

export function SmoothAreaChart({ points, ariaLabel, valueLabel }: SmoothAreaChartProps) {
  const gradientId = `overview-token-area-${useId().replace(/:/g, "")}`;
  const [activeIndex, setActiveIndex] = useState<number | null>(null);
  const mapped = chartPoints(points);
  const line = smoothPath(mapped);
  const area = mapped.length > 0 ? `${line} L ${mapped.at(-1)?.x ?? 0} 82 L ${mapped[0].x} 82 Z` : "";

  return (
    <div aria-label={ariaLabel} className="overview-chart" role="img">
      <svg aria-hidden="true" className="overview-chart__svg" preserveAspectRatio="none" viewBox="0 0 100 88">
        <defs>
          <linearGradient id={gradientId} x1="0" x2="0" y1="0" y2="1">
            <stop offset="0%" stopColor="var(--lg-chart-token-fill)" stopOpacity=".34" />
            <stop offset="100%" stopColor="var(--lg-chart-token-fill)" stopOpacity="0" />
          </linearGradient>
        </defs>
        <path className="overview-chart__area" d={area} fill={`url(#${gradientId})`} />
        <path className="overview-chart__line" d={line} data-series="line" />
      </svg>
      <div className="overview-chart__points">
        {mapped.map((point, index) => {
          const label = `${point.label}，${valueLabel(point.value)}`;
          return (
            <button
              aria-label={label}
              className="overview-chart__marker"
              key={`${point.label}-${index}`}
              onBlur={() => setActiveIndex((current) => current === index ? null : current)}
              onFocus={() => setActiveIndex(index)}
              onMouseEnter={() => setActiveIndex(index)}
              onMouseLeave={() => setActiveIndex((current) => current === index ? null : current)}
              style={{ left: `${point.x}%`, top: `${(point.y / 88) * 100}%` }}
              tabIndex={0}
              type="button"
            />
          );
        })}
      </div>
      {activeIndex != null && mapped[activeIndex] && (
        <div className="overview-chart__tooltip" role="tooltip">
          <strong>{mapped[activeIndex].label}</strong>
          <span>{valueLabel(mapped[activeIndex].value)}</span>
        </div>
      )}
    </div>
  );
}
