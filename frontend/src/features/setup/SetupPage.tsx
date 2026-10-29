// First-run setup guide: connect → projects → boards → fields → increment →
// sync, one step at a time, using the same sections as Settings. Each step
// is ticked off from the saved settings, so the guide can be left and resumed.

import { useState } from "react";
import { useNavigate } from "react-router-dom";

import { useDashboard, useSettings, useSyncMutation } from "@/api/queries";
import type { SettingsView } from "@/api/types";
import { BoardsSection } from "@/features/settings/BoardsSection";
import { ConnectionSection } from "@/features/settings/ConnectionSection";
import { FieldMappingSection } from "@/features/settings/FieldMappingSection";
import { IncrementsSection } from "@/features/settings/IncrementsSection";
import { ProjectsSection } from "@/features/settings/ProjectsSection";
import { timeAgo } from "@/lib/format";
import { useUiStore } from "@/store/ui";

interface Step {
  title: string;
  why: string;
  done: (s: SettingsView, synced: boolean) => boolean;
  optional?: boolean;
}

const STEPS: Step[] = [
  {
    title: "Connect to Jira",
    why: "Your Jira address and a personal access token (Data Center) or API token (Cloud). The token stays in the system keychain.",
    done: (s) => !!s.connection?.hasPat,
  },
  {
    title: "Pick projects",
    why: "The projects your team's epics live in. They scope the board list and new increment queries.",
    done: (s) => s.projects.length > 0,
  },
  {
    title: "Pick team boards",
    why: "An increment's sprints are these boards' sprints in its dates, and all work in them is tracked, including work outside the plan. Without boards, sprints are matched by name.",
    done: (s) => s.boards.length > 0,
    optional: true,
  },
  {
    title: "Check the fields",
    why: "Which Jira fields hold story points, sprints and epic links. Found automatically; use Check to confirm the team fills them in.",
    done: (s) => !!s.fieldMapping?.storyPoints && !!s.fieldMapping?.sprint,
  },
  {
    title: "Define the increment",
    why: "Name, dates and the JQL that finds its epics (usually a fix version). Suggest from boards fills it in; Preview shows what it picks up.",
    done: (s) => s.increments.length > 0,
  },
  {
    title: "First sync",
    why: "Pulls the epics, their issues and the sprints' work. Later syncs happen when the app opens, or on a timer (Settings → Sync).",
    done: (_, synced) => synced,
  },
];

export function SetupPage() {
  const { data: settings } = useSettings();
  const { incrementId, syncing, syncDetail, setSyncState } = useUiStore();
  const { data: dashboard } = useDashboard(incrementId);
  const sync = useSyncMutation();
  const navigate = useNavigate();
  const synced = dashboard?.lastSynced != null;
  const [current, setCurrent] = useState<number | null>(null);

  if (!settings) return <div className="empty">Loading…</div>;
  const done = STEPS.map((s) => s.done(settings, synced));
  const step = current ?? Math.max(0, done.findIndex((d) => !d));
  // Steps after the connection need it.
  const reachable = (i: number) => i === 0 || done[0];

  const runSync = async () => {
    if (incrementId == null) return;
    setSyncState(true, "Starting sync…");
    try {
      await sync.mutateAsync(incrementId);
    } catch {
      // Shown below.
    } finally {
      setSyncState(false);
    }
  };

  return (
    <div style={{ maxWidth: 980 }}>
      <h1 className="page-title">
        Setup guide
        <small>
          {done.filter(Boolean).length} of {STEPS.length} done
        </small>
      </h1>
      <div className="setup">
        <ol className="setup-steps">
          {STEPS.map((s, i) => (
            <li key={s.title}>
              <button
                className={`setup-step ${i === step ? "active" : ""} ${done[i] ? "done" : ""}`}
                disabled={!reachable(i)}
                onClick={() => setCurrent(i)}
              >
                <span className="mark">{done[i] ? "✓" : i + 1}</span>
                {s.title}
                {s.optional && <span className="faint"> (optional)</span>}
              </button>
            </li>
          ))}
        </ol>

        <div>
          <p className="muted" style={{ marginTop: 0 }}>
            {STEPS[step].why}
          </p>
          {step === 0 && <ConnectionSection settings={settings} />}
          {step === 1 && <ProjectsSection settings={settings} />}
          {step === 2 && <BoardsSection settings={settings} />}
          {step === 3 && <FieldMappingSection settings={settings} />}
          {step === 4 && <IncrementsSection settings={settings} />}
          {step === 5 && (
            <div className="card section">
              <h3>Sync</h3>
              {incrementId == null ? (
                <p className="muted">Define an increment first.</p>
              ) : (
                <>
                  <p className="muted">
                    {synced
                      ? `Synced ${timeAgo(dashboard?.lastSynced)}. You're set up.`
                      : "The first sync takes a minute or two for a large increment."}
                  </p>
                  {syncing && <p className="faint">{syncDetail}</p>}
                  {sync.isError && <div className="error-banner">{String(sync.error)}</div>}
                  <div className="row">
                    <button className="btn" onClick={runSync} disabled={syncing}>
                      {syncing ? "Syncing…" : synced ? "Sync again" : "Sync now"}
                    </button>
                    {synced && (
                      <button className="btn secondary" onClick={() => navigate("/")}>
                        Open the dashboard
                      </button>
                    )}
                  </div>
                </>
              )}
            </div>
          )}

          <div className="row">
            <button className="btn secondary" disabled={step === 0} onClick={() => setCurrent(step - 1)}>
              ← Back
            </button>
            {step < STEPS.length - 1 && (
              <button
                className={done[step] ? "btn" : "btn secondary"}
                disabled={!done[0]}
                onClick={() => setCurrent(step + 1)}
              >
                {done[step] || STEPS[step].optional ? "Next →" : "Skip for now →"}
              </button>
            )}
            <span className="spacer" style={{ flex: 1 }} />
            <button className="btn secondary" onClick={() => navigate("/settings")}>
              All settings
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
