import { useEffect, useState } from "react";
import type { JSX } from "react";
import { RollingNumber } from "./RollingNumber";
import type { LatencyHudMetric } from "./latencyHud";

export interface GatewayHudProps {
  ingress: LatencyHudMetric;
  upstream: LatencyHudMetric;
}

const REDUCED_MOTION_QUERY = "(prefers-reduced-motion: reduce)";

function currentReducedMotion() {
  return typeof window !== "undefined"
    && typeof window.matchMedia === "function"
    && window.matchMedia(REDUCED_MOTION_QUERY).matches;
}

function useReducedMotion() {
  const [reduced, setReduced] = useState(currentReducedMotion);

  useEffect(() => {
    if (typeof window.matchMedia !== "function") return undefined;
    const query = window.matchMedia(REDUCED_MOTION_QUERY);
    const update = () => setReduced(query.matches);
    query.addEventListener?.("change", update);
    return () => query.removeEventListener?.("change", update);
  }, []);

  return reduced;
}

function accessibleValue(metric: LatencyHudMetric, unit: string) {
  return metric.display === "--" ? "暂无数据" : `${metric.display} ${unit}`;
}

export function GatewayHud({ ingress, upstream }: GatewayHudProps): JSX.Element {
  const reducedMotion = useReducedMotion();
  const ingressFillKey = reducedMotion ? `ingress:${ingress.display}:${ingress.fillRatio}` : "ingress";
  const upstreamFillKey = reducedMotion ? `upstream:${upstream.display}:${upstream.fillRatio}` : "upstream";
  const ingressFillWidth = `${ingress.fillRatio * 100}%`;
  const upstreamFillWidth = `${upstream.fillRatio * 100}%`;

  return (
    <div className="overview-gateway-hud" role="group" aria-label="网关延迟">
      <section className="overview-gateway-hud__secondary">
        <div className="overview-gateway-hud__secondary-head">
          <span className="overview-gateway-hud__label">入口处理</span>
          <span className="overview-gateway-hud__value overview-gateway-hud__value--secondary">
            <RollingNumber
              value={ingress.display}
              ariaLabel={accessibleValue(ingress, "毫秒")}
              integerSlots={3}
              directionValue={ingress.value}
            />
            <span className="overview-gateway-hud__unit overview-gateway-hud__unit--secondary" aria-hidden="true">ms</span>
          </span>
        </div>
        <span className="overview-gateway-hud__track overview-gateway-hud__track--ingress" aria-hidden="true">
          <i
            key={ingressFillKey}
            className={`overview-gateway-hud__fill overview-gateway-hud__fill--ingress${reducedMotion ? " is-reduced-update" : ""}`}
            data-testid="ingress-fill"
            style={{ left: "0%", width: ingressFillWidth }}
          />
          <span className="overview-gateway-hud__segments">
            {[1, 2, 3, 4, 5].map((segment) => (
              <i key={segment} />
            ))}
          </span>
        </span>
      </section>

      <section className="overview-gateway-hud__primary">
        <span className="overview-gateway-hud__label">服务商首响</span>
        <span className={`overview-gateway-hud__value overview-gateway-hud__value--primary${upstream.display === "--" ? " is-unavailable" : ""}`}>
          <RollingNumber
            value={upstream.display}
            ariaLabel={accessibleValue(upstream, "秒")}
            integerSlots={3}
            directionValue={upstream.value}
          />
          <span className="overview-gateway-hud__unit overview-gateway-hud__unit--primary" aria-hidden="true">s</span>
        </span>
        <span className="overview-gateway-hud__track overview-gateway-hud__track--upstream" aria-hidden="true">
          <i
            key={upstreamFillKey}
            className={`overview-gateway-hud__fill overview-gateway-hud__fill--upstream${reducedMotion ? " is-reduced-update" : ""}`}
            data-testid="upstream-fill"
            style={{ left: "0%", width: upstreamFillWidth }}
          />
        </span>
      </section>
    </div>
  );
}
