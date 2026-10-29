// The judgement calls behind the verdicts — when an epic is at risk, when
// work is ageing, when a sprint deserves an insight. Apply immediately.

import { useEffect, useState, type ReactNode } from "react";
import { useQueryClient } from "@tanstack/react-query";

import { api } from "@/api/client";
import type { SettingsView, Thresholds } from "@/api/types";

type ShareKey = Exclude<keyof Thresholds, "ageingDays">;

const SHARES: { key: ShareKey; label: string; help: string }[] = [
  {
    key: "onTrackLikelihood",
    label: "On track at",
    help: "Chance of finishing an epic by its target (from the forecast) that counts as on track.",
  },
  { key: "atRiskLikelihood", label: "At risk down to", help: "Below this chance, the epic is off track." },
  {
    key: "atRiskLag",
    label: "Lag before at risk",
    help: "Before two sprints have closed: how far progress may trail elapsed time (twice this is off track).",
  },
  {
    key: "minEstimateCoverage",
    label: "Estimated items for SP",
    help: "Share of items that must be estimated for progress to be measured in story points, not items.",
  },
  { key: "unplannedShareWarn", label: "Unplanned work warning", help: "Insight when a sprint's unplanned share passes this." },
  { key: "sprintSpillWarn", label: "Spillover warning", help: "Insight when more of a sprint's commitment spills than this." },
];

export function ThresholdsSection({ settings }: { settings: SettingsView }) {
  const qc = useQueryClient();
  const [draft, setDraft] = useState<Thresholds>(settings.thresholds);
  const [status, setStatus] = useState<string | null>(null);

  useEffect(() => setDraft(settings.thresholds), [settings.thresholds]);

  const pct = (v: number) => String(Math.round(v * 100));
  const save = async () => {
    try {
      const saved = await api.saveThresholds(draft);
      setDraft(saved);
      setStatus("Saved — every screen uses the new values now.");
      qc.invalidateQueries();
    } catch (e) {
      setStatus(String(e));
    }
  };
  const reset = () =>
    setDraft({
      minEstimateCoverage: 0.7,
      onTrackLikelihood: 0.85,
      atRiskLikelihood: 0.5,
      atRiskLag: 0.15,
      ageingDays: 0,
      unplannedShareWarn: 0.3,
      sprintSpillWarn: 0.25,
    });

  return (
    <div className="card section">
      <h3>Thresholds</h3>
      <div className="field-grid">
        {SHARES.map((s) => (
          <ThresholdRow key={s.key} label={s.label} help={s.help}>
            <input
              className="input"
              type="number"
              min={0}
              max={100}
              style={{ width: 90 }}
              value={pct(draft[s.key])}
              onChange={(e) => setDraft({ ...draft, [s.key]: Number(e.target.value) / 100 })}
            />{" "}
            %
          </ThresholdRow>
        ))}
        <ThresholdRow label="Ageing after" help="Work in progress longer than this is ageing. 0 = one sprint.">
          <input
            className="input"
            type="number"
            min={0}
            style={{ width: 90 }}
            value={draft.ageingDays}
            onChange={(e) => setDraft({ ...draft, ageingDays: Math.max(0, Number(e.target.value)) })}
          />{" "}
          days
        </ThresholdRow>
      </div>
      <div className="row mt">
        <button className="btn" onClick={save}>
          Save thresholds
        </button>
        <button className="btn secondary" onClick={reset}>
          Reset to defaults
        </button>
        {status && <span className="faint">{status}</span>}
      </div>
    </div>
  );
}

function ThresholdRow({ label, help, children }: { label: string; help: string; children: ReactNode }) {
  return (
    <>
      <label>{label}</label>
      <div>
        <div>{children}</div>
        <div className="faint">{help}</div>
      </div>
    </>
  );
}
