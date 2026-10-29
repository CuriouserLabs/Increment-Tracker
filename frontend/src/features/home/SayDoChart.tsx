// Say/Do and velocity: per sprint, what the team committed at the start and
// how much of that it finished (labelled with the say/do %), plus velocity —
// everything done in the sprint, additions included — against its average.
// One axis: story points. Click a sprint to drill in.

import {
  Bar,
  CartesianGrid,
  ComposedChart,
  LabelList,
  Legend,
  Line,
  ReferenceLine,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import { useNavigate } from "react-router-dom";

import type { SprintCompletionPoint } from "@/api/types";
import { Hint } from "@/components/Hint";
import { axisStyle, chartMargin, legendProps, tooltipStyle } from "@/lib/chart";
import { fmtPct, fmtSp } from "@/lib/format";

export function SayDoChart({ points }: { points: SprintCompletionPoint[] }) {
  const navigate = useNavigate();
  const closed = points.filter((p) => p.state === "closed");
  const avgVelocity = closed.length > 0 ? closed.reduce((s, p) => s + p.doneSp, 0) / closed.length : null;
  const sayDo = (p: SprintCompletionPoint) => (p.committedSp > 0 ? fmtPct(p.completionRate) : "");
  const open = (d: unknown) => {
    const p = d as SprintCompletionPoint | undefined;
    if (p) navigate(`/sprints/${p.sprintId}`);
  };

  return (
    <div className="card">
      <h3>
        Say/Do and velocity
        <Hint text="Committed: SP in the sprint when it started. Done of committed: those finished by the sprint's close; the label is say/do = done of committed ÷ committed. Velocity: all SP finished in the sprint, work added mid-sprint included. The active sprint shows progress so far." />
      </h3>
      {points.length === 0 ? (
        <div className="empty">No started sprints yet.</div>
      ) : (
        <ResponsiveContainer width="100%" height={240}>
          <ComposedChart data={points} margin={chartMargin} barGap={2}>
            <CartesianGrid stroke="var(--border)" strokeDasharray="3 3" vertical={false} />
            <XAxis dataKey="name" {...axisStyle} />
            <YAxis {...axisStyle} />
            <Tooltip
              {...tooltipStyle}
              cursor={{ fill: "rgba(255,255,255,0.04)" }}
              formatter={(v: number, name: string) => [`${fmtSp(v)} SP`, name]}
            />
            <Legend {...legendProps} />
            <Bar
              dataKey="committedSp"
              name="Committed"
              fill="var(--series-1-soft)"
              radius={[4, 4, 0, 0]}
              onClick={open}
              cursor="pointer"
            />
            <Bar
              dataKey="committedDoneSp"
              name="Done of committed"
              fill="var(--series-1)"
              radius={[4, 4, 0, 0]}
              onClick={open}
              cursor="pointer"
            >
              <LabelList
                valueAccessor={(entry: { payload?: SprintCompletionPoint }) =>
                  entry.payload ? sayDo(entry.payload) : ""
                }
                position="insideTop"
                fill="var(--text)"
                fontSize={11}
              />
            </Bar>
            <Line
              type="linear"
              dataKey="doneSp"
              name="Velocity"
              stroke="var(--text)"
              strokeWidth={2}
              dot={{ r: 4, strokeWidth: 2, stroke: "var(--bg-raised)" }}
            />
            {avgVelocity != null && (
              <ReferenceLine
                y={avgVelocity}
                stroke="var(--text-faint)"
                strokeDasharray="4 4"
                label={{
                  value: `avg ${fmtSp(Math.round(avgVelocity * 10) / 10)}`,
                  position: "insideTopRight",
                  fill: "var(--text-faint)",
                  fontSize: 11,
                }}
              />
            )}
          </ComposedChart>
        </ResponsiveContainer>
      )}
    </div>
  );
}
