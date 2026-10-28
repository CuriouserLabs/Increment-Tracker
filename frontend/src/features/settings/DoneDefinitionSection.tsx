// What counts as delivered: resolutions that mean "closed without
// delivering" and done-category statuses that aren't delivered yet. Both
// are picked from the Jira instance's own lists.

import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";

import { api } from "@/api/client";
import { keys } from "@/api/queries";
import type { DoneDefinition, SettingsView } from "@/api/types";

/** Case- and apostrophe-insensitive, matching the backend's comparison. */
const normalize = (name: string) => name.trim().toLowerCase().replace(/['’]/g, "");

export function DoneDefinitionSection({ settings }: { settings: SettingsView }) {
  const qc = useQueryClient();
  const [enabled, setEnabled] = useState(false);
  const resolutions = useQuery({
    queryKey: ["jira-resolutions"],
    queryFn: api.listJiraResolutions,
    enabled,
  });
  const doneStatuses = useQuery({
    queryKey: ["jira-done-statuses"],
    queryFn: api.listDoneStatuses,
    enabled,
  });
  const def = settings.doneDefinition;

  const save = async (next: DoneDefinition) => {
    await api.saveDoneDefinition(next);
    qc.invalidateQueries({ queryKey: keys.settings });
  };

  const toggle = (list: string[], name: string) =>
    list.some((n) => normalize(n) === normalize(name))
      ? list.filter((n) => normalize(n) !== normalize(name))
      : [...list, name];

  const error = resolutions.error ?? doneStatuses.error;
  const loading = resolutions.isFetching || doneStatuses.isFetching;

  return (
    <div className="card section">
      <h3>Definition of done</h3>
      <p className="muted">
        Descoped: {def.descopedResolutions.join(", ") || "none"}
        <br />
        Not delivered yet: {def.notDoneStatuses.join(", ") || "none"}
      </p>
      {error != null && <div className="error-banner">{String(error)}</div>}
      {!enabled ? (
        <button className="btn secondary" onClick={() => setEnabled(true)}>
          Edit with Jira's resolutions and statuses
        </button>
      ) : loading ? (
        <p className="muted">Loading from Jira…</p>
      ) : (
        <>
          <p className="faint">
            Resolutions that mean "closed without delivering" — these issues leave both sides
            of the progress math:
          </p>
          <ChipList
            names={resolutions.data ?? []}
            selected={def.descopedResolutions}
            onToggle={(name) =>
              save({ ...def, descopedResolutions: toggle(def.descopedResolutions, name) })
            }
          />
          <p className="faint mt">
            Done statuses that aren't delivered yet (e.g. "Ready for Release") — counted as in
            progress:
          </p>
          <ChipList
            names={doneStatuses.data ?? []}
            selected={def.notDoneStatuses}
            onToggle={(name) =>
              save({ ...def, notDoneStatuses: toggle(def.notDoneStatuses, name) })
            }
          />
          <p className="faint mt">Changes apply on the next sync.</p>
        </>
      )}
    </div>
  );
}

function ChipList({
  names,
  selected,
  onToggle,
}: {
  names: string[];
  selected: string[];
  onToggle: (name: string) => void;
}) {
  const isOn = (name: string) => selected.some((s) => normalize(s) === normalize(name));
  if (names.length === 0) return <p className="muted">Nothing to choose from.</p>;
  return (
    <div className="checks">
      {names.map((name) => (
        <label key={name} className={`chip ${isOn(name) ? "active" : ""}`}>
          <input
            type="checkbox"
            style={{ display: "none" }}
            checked={isOn(name)}
            onChange={() => onToggle(name)}
          />
          {name}
        </label>
      ))}
    </div>
  );
}
