// Burn-up (not burn-down): the rising scope line makes scope creep visible;
// dips in the done line are honest reopens. Points sit on a real time axis
// (sprint closes, now, and the increment end as the target).

import {
  CartesianGrid,
  Legend,
  Line,
  LineChart,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";

import type { BurnupPoint } from "@/api/types";
import { fmtDate } from "@/lib/format";

export function BurnupChart({ points }: { points: BurnupPoint[] }) {
  const data = points.map((p) => ({ ...p, t: new Date(p.date).getTime() }));
  const labelAt = new Map(data.map((p) => [p.t, p.label]));

  return (
    <div className="card">
      <h3>Burn-up — done vs scope</h3>
      <ResponsiveContainer width="100%" height={220}>
        <LineChart data={data} margin={{ top: 4, right: 12, bottom: 0, left: -16 }}>
          <CartesianGrid stroke="var(--border)" strokeDasharray="3 3" />
          <XAxis
            dataKey="t"
            type="number"
            scale="time"
            domain={["dataMin", "dataMax"]}
            ticks={data.map((p) => p.t)}
            tickFormatter={(t: number) => labelAt.get(t) ?? ""}
            stroke="var(--text-faint)"
            fontSize={11}
          />
          <YAxis stroke="var(--text-faint)" fontSize={11} />
          <Tooltip
            contentStyle={{
              background: "var(--bg-raised)",
              border: "1px solid var(--border)",
              borderRadius: 8,
            }}
            labelStyle={{ color: "var(--text)" }}
            labelFormatter={(t: number) => `${labelAt.get(t) ?? ""} · ${fmtDate(new Date(t).toISOString())}`}
          />
          <Legend wrapperStyle={{ fontSize: 12 }} />
          <Line
            type="stepAfter"
            dataKey="scopeSp"
            name="Scope"
            stroke="var(--text-faint)"
            strokeDasharray="4 4"
            dot={false}
          />
          <Line
            type="linear"
            dataKey="idealSp"
            name="Ideal"
            stroke="var(--accent)"
            strokeDasharray="2 4"
            dot={false}
          />
          <Line
            type="linear"
            dataKey="doneSp"
            name="Done"
            stroke="var(--good)"
            strokeWidth={2}
            dot={{ r: 3 }}
            connectNulls={false}
          />
        </LineChart>
      </ResponsiveContainer>
    </div>
  );
}
