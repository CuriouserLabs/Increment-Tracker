// "What changed this week" at a glance; the full lists live on /changes.

import { useNavigate } from "react-router-dom";

import { useChanges } from "@/api/queries";
import { Hint } from "@/components/Hint";
import { fmtPct, fmtSigned, fmtSp } from "@/lib/format";

export function ChangesCard({ incrementId }: { incrementId: number }) {
  const { data } = useChanges(incrementId, 7);
  const navigate = useNavigate();
  if (!data) return <div className="card" />;

  const progressDelta = Math.round((data.progressNow - data.progressThen) * 100);
  const scopeDelta = data.scopeThenSp == null ? null : data.scopeNowSp - data.scopeThenSp;
  const lines: [string, string][] = [
    ["Progress", `${fmtPct(data.progressThen)} → ${fmtPct(data.progressNow)} (${progressDelta >= 0 ? "+" : ""}${progressDelta} pts)`],
    ["Finished", `${data.completed.length} issue(s) · ${fmtSp(data.completedSp)} SP`],
    ["Epics completed", data.epicsCompleted.length > 0 ? data.epicsCompleted.map((e) => e.key).join(", ") : "none"],
    ["New work", `${data.created.length} issue(s) created`],
    ["Reopened", `${data.reopened.length} issue(s)`],
    ["Scope", scopeDelta == null ? "no sync a week ago" : `${fmtSigned(scopeDelta)} SP`],
  ];

  return (
    <div className="card clickable" onClick={() => navigate("/changes")} role="link">
      <h3>
        Last 7 days
        <Hint text="Rebuilt from the issues' history: what finished, was created or reopened since a week ago, and progress then versus now. Click for the lists." />
      </h3>
      <dl className="facts">
        {lines.map(([k, v]) => (
          <div key={k}>
            <dt>{k}</dt>
            <dd>{v}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
}
