// Custom-field mapping, picked by name from the instance's own fields
// (auto-discovered on the first sync). "Check" counts how many recent issues
// of the selected projects fill the field in — the quick way to tell which of
// two "Story Points" fields the team actually uses.

import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";

import { api } from "@/api/client";
import { keys } from "@/api/queries";
import type { FieldMapping, JiraField, SettingsView } from "@/api/types";

const EMPTY: FieldMapping = {
  storyPoints: null,
  storyPointsFallbacks: [],
  epicLink: null,
  sprint: null,
  epicStart: null,
  epicEnd: null,
};

type SingleField = Exclude<keyof FieldMapping, "storyPointsFallbacks">;

const FIELDS: { key: SingleField; label: string; kind: string; help: string }[] = [
  { key: "storyPoints", label: "Story Points", kind: "number", help: "The estimate progress is weighted by." },
  { key: "sprint", label: "Sprint", kind: "sprint", help: "Required: sprints, commitment and spillover come from it." },
  { key: "epicLink", label: "Epic Link", kind: "epic_link", help: "Data Center. Leave empty on Cloud, where issues use Parent." },
  { key: "epicStart", label: "Epic start date", kind: "date", help: "Usually Target start. Places epics on the timeline; the Epic plan writes it." },
  { key: "epicEnd", label: "Epic end date", kind: "date", help: "Usually Target end (else Due date): the epic's target on the delivery board; the Epic plan writes it." },
];

export function FieldMappingSection({ settings }: { settings: SettingsView }) {
  const qc = useQueryClient();
  const [mapping, setMapping] = useState<FieldMapping>(EMPTY);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const { data: fields = [], error: listError } = useQuery({
    queryKey: keys.jiraFields,
    queryFn: api.listJiraFields,
    enabled: !!settings.connection,
    staleTime: Infinity,
  });

  useEffect(() => {
    if (settings.fieldMapping) setMapping(settings.fieldMapping);
  }, [settings.fieldMapping]);

  const act = async (task: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    setSaved(false);
    try {
      await task();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  const discover = () =>
    act(async () => {
      setMapping(await api.discoverFields());
      qc.invalidateQueries({ queryKey: keys.settings });
    });
  const save = () =>
    act(async () => {
      await api.saveFieldMapping(mapping);
      qc.invalidateQueries({ queryKey: keys.settings });
      setSaved(true);
    });

  const numberFields = fields.filter((f) => f.kind === "number");
  const fallbacks = mapping.storyPointsFallbacks;

  return (
    <div className="card section">
      <h3>Field mapping</h3>
      <p className="faint">
        Found automatically on the first sync. Change a field if the numbers look wrong — for example when
        the instance has more than one Story Points field.
      </p>
      {(error || listError) && <div className="error-banner">{error ?? String(listError)}</div>}
      <div className="field-grid">
        {FIELDS.map((f) => (
          <FieldPicker
            key={f.key}
            label={f.label}
            help={f.help}
            kind={f.kind}
            fields={fields}
            value={mapping[f.key]}
            onChange={(v) => setMapping({ ...mapping, [f.key]: v })}
          />
        ))}
        <label>More Story Points fields</label>
        <div>
          <div className="row" style={{ flexWrap: "wrap", gap: 6 }}>
            {fallbacks.map((id) => (
              <button
                key={id}
                className="chip active"
                onClick={() => setMapping({ ...mapping, storyPointsFallbacks: fallbacks.filter((x) => x !== id) })}
              >
                {fieldName(fields, id)} ✕
              </button>
            ))}
            <select
              className="select"
              value=""
              onChange={(e) =>
                e.target.value &&
                setMapping({ ...mapping, storyPointsFallbacks: [...fallbacks, e.target.value] })
              }
            >
              <option value="">+ Add a field…</option>
              {numberFields
                .filter((f) => f.id !== mapping.storyPoints && !fallbacks.includes(f.id))
                .map((f) => (
                  <option key={f.id} value={f.id}>
                    {f.name}
                  </option>
                ))}
            </select>
          </div>
          <div className="faint">Read in order when the first is empty (Cloud team-managed projects use another field).</div>
        </div>
      </div>
      <div className="row mt">
        <button className="btn" onClick={save} disabled={busy}>
          Save mapping
        </button>
        <button className="btn secondary" onClick={discover} disabled={busy}>
          {busy ? "Working…" : "Find automatically"}
        </button>
        {saved && <span className="faint">Saved — applies on the next sync.</span>}
      </div>
    </div>
  );
}

function fieldName(fields: JiraField[], id: string): string {
  return fields.find((f) => f.id === id)?.name ?? id;
}

function FieldPicker({
  label,
  help,
  kind,
  fields,
  value,
  onChange,
}: {
  label: string;
  help: string;
  kind: string;
  fields: JiraField[];
  value: string | null;
  onChange: (v: string | null) => void;
}) {
  const [usage, setUsage] = useState<string | null>(null);
  const suitable = fields.filter((f) => f.kind === kind);
  const others = fields.filter((f) => f.kind !== kind);
  const known = value == null || fields.some((f) => f.id === value);
  // Two fields can share a name; then the id tells them apart.
  const label_ = (f: JiraField) =>
    fields.filter((x) => x.name === f.name).length > 1 ? `${f.name} (${f.id})` : f.name;

  const check = async () => {
    if (!value) return;
    setUsage("Counting…");
    try {
      const u = await api.fieldUsage(value);
      setUsage(
        u.total > 0
          ? `Filled in on ${u.withValue.toLocaleString()} of ${u.total.toLocaleString()} issues created in the last year`
          : "No issues created in the last year to check against",
      );
    } catch (e) {
      setUsage(String(e));
    }
  };

  return (
    <>
      <label>{label}</label>
      <div>
        <div className="row" style={{ gap: 8 }}>
          <select
            className="select"
            style={{ minWidth: 280 }}
            value={value ?? ""}
            onChange={(e) => {
              setUsage(null);
              onChange(e.target.value || null);
            }}
          >
            <option value="">— none —</option>
            {!known && <option value={value!}>{value}</option>}
            {suitable.length > 0 && (
              <optgroup label="Suggested">
                {suitable.map((f) => (
                  <option key={f.id} value={f.id}>
                    {label_(f)}
                  </option>
                ))}
              </optgroup>
            )}
            {others.length > 0 && (
              <optgroup label="Other fields">
                {others.map((f) => (
                  <option key={f.id} value={f.id}>
                    {label_(f)}
                  </option>
                ))}
              </optgroup>
            )}
          </select>
          {value && (
            <button className="btn secondary small" onClick={check}>
              Check
            </button>
          )}
        </div>
        <div className="faint">{usage ?? help}</div>
      </div>
    </>
  );
}
