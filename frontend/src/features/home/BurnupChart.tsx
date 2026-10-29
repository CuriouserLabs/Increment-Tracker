// Burn-up (not burn-down): the rising scope line makes scope creep visible;
// dips in the done line are honest reopens. Points sit on a real time axis
// (sprint closes, now, sprints to come and the increment end). From "Now"
// on, the band is the forecast: 85% of simulations land above its floor.

import {
  Area,
  CartesianGrid,
  ComposedChart,
  Legend,
  Line,
  ReferenceLine,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";

import type { BurnupPoint } from "@/api/types";
import { Hint } from "@/components/Hint";
import { axisStyle, chartMargin, legendProps, tooltipStyle } from "@/lib/chart";
import { fmtDate, fmtSp } from "@/lib/format";

export function BurnupChart({ points }: { points: BurnupPoint[] }) {
  const data = points.map((p) => ({
    ...p,
    t: new Date(p.date).getTime(),
    band: p.forecastLow != null && p.forecastHigh != null ? [p.forecastLow, p.forecastHigh] : null,
  }));
  const labelAt = new Map(data.map((p) => [p.t, p.label]));
  const hasCone = data.some((p) => p.band != null);
  const now = data.find((p) => p.label === "Now");

  return (
    <div className="card">
      <h3>
        Burn-up — done vs scope
        <Hint
          text={
            "Done: story points of the increment's scope done at each point, replayed from status history. " +
            "Scope: the baseline at the start, then each sync. Ideal: scope × share of the increment elapsed." +
            (hasCone
              ? " Forecast: 85% of simulations reach at least the band's floor, half reach the dashed line."
              : "")
          }
        />
      </h3>
      <ResponsiveContainer width="100%" height={240}>
        <ComposedChart data={data} margin={chartMargin}>
          <CartesianGrid stroke="var(--border)" strokeDasharray="3 3" vertical={false} />
          <XAxis
            dataKey="t"
            type="number"
            scale="linear"
            domain={["dataMin", "dataMax"]}
            ticks={data.map((p) => p.t)}
            tickFormatter={(t: number) => labelAt.get(t) ?? ""}
            {...axisStyle}
          />
          <YAxis {...axisStyle} />
          <Tooltip
            {...tooltipStyle}
            labelFormatter={(t: number) => `${labelAt.get(t) ?? ""} · ${fmtDate(new Date(t).toISOString())}`}
            formatter={(v: number | number[], name: string) =>
              Array.isArray(v) ? [`${fmtSp(v[0])}–${fmtSp(v[1])} SP`, name] : [`${fmtSp(v)} SP`, name]
            }
          />
          <Legend {...legendProps} />
          {now && (
            <ReferenceLine
              x={now.t}
              stroke="var(--text-faint)"
              strokeDasharray="2 3"
              label={{ value: "now", position: "insideTopLeft", fill: "var(--text-faint)", fontSize: 10 }}
            />
          )}
          {hasCone && (
            <Area
              type="linear"
              dataKey="band"
              name="Forecast (P85–P15)"
              stroke="none"
              fill="var(--accent)"
              fillOpacity={0.14}
              connectNulls={false}
              isAnimationActive={false}
            />
          )}
          <Line
            type="stepAfter"
            dataKey="scopeSp"
            name="Scope"
            stroke="var(--text-faint)"
            strokeWidth={2}
            strokeDasharray="4 4"
            dot={false}
          />
          <Line
            type="linear"
            dataKey="idealSp"
            name="Ideal"
            stroke="var(--text-dim)"
            strokeDasharray="2 4"
            dot={false}
          />
          {hasCone && (
            <Line
              type="linear"
              dataKey="forecastMid"
              name="Forecast (median)"
              stroke="var(--accent)"
              strokeWidth={2}
              strokeDasharray="6 4"
              dot={false}
              connectNulls={false}
            />
          )}
          <Line
            type="linear"
            dataKey="doneSp"
            name="Done"
            stroke="var(--good)"
            strokeWidth={2}
            dot={{ r: 4, strokeWidth: 2, stroke: "var(--bg-raised)" }}
            connectNulls={false}
          />
        </ComposedChart>
      </ResponsiveContainer>
    </div>
  );
}
