// Data health: the gaps in Jira and in the configuration that make the
// numbers less trustworthy, each with the issues behind it.

import { useNavigate } from "react-router-dom";

import { useHealth, useSettings } from "@/api/queries";
import { openKeysInJira, MAX_JQL_KEYS } from "@/lib/jira";
import { useUiStore } from "@/store/ui";

export function HealthPage() {
  const { incrementId } = useUiStore();
  const { data, isLoading, error } = useHealth(incrementId);
  const { data: settings } = useSettings();
  const navigate = useNavigate();

  if (isLoading) return <div className="empty">Checking data health…</div>;
  if (error) return <div className="error-banner">{String(error)}</div>;
  if (!data) return null;

  const baseUrl = settings?.connection?.baseUrl;

  return (
    <div>
      <h1 className="page-title">
        Data health
        <small>
          {data.checks.length === 0 ? "nothing to fix" : `${data.checks.length} thing(s) to look at`}
        </small>
      </h1>

      {data.checks.map((c) => (
        <div key={c.id} className={`insight ${c.severity}`}>
          <div className="health-check" style={{ flex: 1 }}>
            <div>
              <div className="title">{c.title}</div>
              <div className="detail">{c.detail}</div>
              {c.keys.length > 0 && (
                <div className="faint" style={{ marginTop: 4 }}>
                  {c.keys.slice(0, 12).join(", ")}
                  {c.keys.length > 12 ? ` and ${c.keys.length - 12} more` : ""}
                </div>
              )}
            </div>
            <div className="actions">
              {c.keys.length > 0 && (
                <button
                  className="btn secondary small"
                  title={c.keys.length > MAX_JQL_KEYS ? `Opens the first ${MAX_JQL_KEYS}` : undefined}
                  onClick={() => openKeysInJira(baseUrl, c.keys)}
                >
                  Open in Jira ↗
                </button>
              )}
              {c.link && (
                <button className="btn secondary small" onClick={() => navigate(c.link!)}>
                  Fix →
                </button>
              )}
            </div>
          </div>
        </div>
      ))}

      <div className="card mt">
        <h3>Last sync</h3>
        {data.syncWarnings.length === 0 ? (
          <div className="faint">The last sync reported no problems.</div>
        ) : (
          <ul className="warnings">
            {data.syncWarnings.map((w) => (
              <li key={w}>{w}</li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}
