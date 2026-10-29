// Per-sprint commitment reliability. Left stack = what was committed at
// sprint start (done / not done), right stack = what was added mid-sprint
// (done / not done) — each SP counted once. Click a bar to drill in.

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

import type { SprintCompletionPoint } from "@/api/types";
import { legendProps } from "@/lib/chart";

export function SprintCompletionChart({ points }: { points: SprintCompletionPoint[] }) {
  const navigate = useNavigate();
  const open = (p: SprintCompletionPoint | undefined) => {
    if (p) navigate(`/sprints/${p.sprintId}`);
  };
  const data = points.map((p) => ({
    ...p,
    committedOpenSp: p.committedSp - p.committedDoneSp,
    addedOpenSp: p.addedSp - p.addedDoneSp,
  }));
  const bar = { onClick: (d: unknown) => open(d as SprintCompletionPoint) };

  return (
    <div className="card">
      <h3>Sprint completion — committed vs added</h3>
      <ResponsiveContainer width="100%" height={220}>
        <BarChart data={data} margin={{ top: 4, right: 12, bottom: 0, left: -16 }}>
          <CartesianGrid stroke="var(--border)" strokeDasharray="3 3" />
          <XAxis dataKey="name" stroke="var(--text-faint)" fontSize={11} />
          <YAxis stroke="var(--text-faint)" fontSize={11} />
          <Tooltip
            cursor={{ fill: "rgba(255,255,255,0.04)" }}
            contentStyle={{
              background: "var(--bg-raised)",
              border: "1px solid var(--border)",
              borderRadius: 8,
            }}
            labelStyle={{ color: "var(--text)" }}
          />
          <Legend {...legendProps} />
          <Bar dataKey="committedDoneSp" name="Committed, done" stackId="committed" fill="var(--good)" {...bar} />
          <Bar dataKey="committedOpenSp" name="Committed, not done" stackId="committed" fill="var(--bad)" {...bar} />
          <Bar dataKey="addedDoneSp" name="Added, done" stackId="added" fill="var(--accent)" {...bar} />
          <Bar
            dataKey="addedOpenSp"
            name="Added, not done"
            stackId="added"
            fill="var(--accent-soft)"
            {...bar}
          />
        </BarChart>
      </ResponsiveContainer>
    </div>
  );
}
