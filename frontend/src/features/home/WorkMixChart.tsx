// Planned vs unplanned: what each sprint was filled with — the increment's
// epics, other epics, or work with no epic (bugs, support). Shown on the
// increment's progress basis, so unestimated bugs still count when items do.

import {
  Bar,
  BarChart,
  CartesianGrid,
  Legend,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import { useNavigate } from "react-router-dom";

import type { ProgressBasis, SprintCompletionPoint } from "@/api/types";
import { Hint } from "@/components/Hint";
import { axisStyle, chartMargin, legendProps, tooltipStyle } from "@/lib/chart";
import { fmtAmount } from "@/lib/format";

export function WorkMixChart({ points, basis }: { points: SprintCompletionPoint[]; basis: ProgressBasis }) {
  const navigate = useNavigate();
  const bySp = basis === "story_points";
  const data = points.map((p) => ({
    ...p,
    planned: bySp ? p.plannedSp : p.plannedCount,
    otherEpic: bySp ? p.otherEpicSp : p.otherEpicCount,
    noEpic: bySp ? p.noEpicSp : p.noEpicCount,
  }));
  const bar = {
    stackId: "work",
    stroke: "var(--bg-raised)",
    strokeWidth: 2,
    cursor: "pointer",
    onClick: (d: unknown) => {
      const p = d as SprintCompletionPoint | undefined;
      if (p) navigate(`/sprints/${p.sprintId}`);
    },
  };

  return (
    <div className="card">
      <h3>
        Planned vs unplanned work
        <Hint
          text={`Everything in each sprint (${bySp ? "story points" : "items"}), by where it comes from: the increment's epics, other epics, or no epic. Unplanned work is why planned work slips.`}
        />
      </h3>
      {points.length === 0 ? (
        <div className="empty">No started sprints yet.</div>
      ) : (
        <ResponsiveContainer width="100%" height={240}>
          <BarChart data={data} margin={chartMargin}>
            <CartesianGrid stroke="var(--border)" strokeDasharray="3 3" vertical={false} />
            <XAxis dataKey="name" {...axisStyle} />
            <YAxis allowDecimals={!bySp ? false : undefined} {...axisStyle} />
            <Tooltip
              {...tooltipStyle}
              cursor={{ fill: "rgba(255,255,255,0.04)" }}
              formatter={(v: number, name: string) => [fmtAmount(v, basis), name]}
            />
            <Legend {...legendProps} />
            <Bar dataKey="planned" name="Increment epics" fill="var(--series-1)" {...bar} />
            <Bar dataKey="otherEpic" name="Other epics" fill="var(--series-2)" {...bar} />
            <Bar dataKey="noEpic" name="No epic" fill="var(--series-3)" radius={[4, 4, 0, 0]} {...bar} />
          </BarChart>
        </ResponsiveContainer>
      )}
    </div>
  );
}
