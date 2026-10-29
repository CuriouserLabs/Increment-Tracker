// High-signal insight cards, hard-capped at 7 by the backend. Each card
// explains why it fired and opens the page with the evidence.

import { useNavigate } from "react-router-dom";

import type { Insight } from "@/api/types";

export function InsightsPanel({ insights }: { insights: Insight[] }) {
  const navigate = useNavigate();
  if (insights.length === 0) return null;
  return (
    <details className="drawer card mb" open={insights.some((i) => i.severity !== "info")}>
      <summary>
        Insights ({insights.length})
        {insights.some((i) => i.severity === "critical") && " — needs attention"}
      </summary>
      <div className="mt">
        {insights.map((i) => (
          <div
            key={i.id}
            className={`insight ${i.severity} ${i.link ? "clickable" : ""}`}
            onClick={i.link ? () => navigate(i.link!) : undefined}
            role={i.link ? "link" : undefined}
          >
            <div style={{ flex: 1 }}>
              <div className="title">{i.title}</div>
              <div className="detail">{i.detail}</div>
            </div>
            {i.link && <span className="faint">View →</span>}
          </div>
        ))}
      </div>
    </details>
  );
}
