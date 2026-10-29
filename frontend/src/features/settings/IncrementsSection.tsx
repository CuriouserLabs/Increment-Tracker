// Increment definitions: name + JQL + dates. JQL is the configurability
// mechanism — Preview runs the same queries a sync would and shows what the
// increment picks up before it's saved. New increments can be suggested from
// the team's board sprints or cloned from the previous one.

import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";

import { api } from "@/api/client";
import { keys, useSaveIncrement } from "@/api/queries";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import type { Increment, IncrementInput, IncrementPreview, PlanHint, SettingsView } from "@/api/types";
import { cloneIncrement, jqlFor } from "@/lib/increments";

type Draft = IncrementInput;

export function IncrementsSection({ settings }: { settings: SettingsView }) {
  const qc = useQueryClient();
  const save = useSaveIncrement();
  const [editing, setEditing] = useState<Draft | null>(null);
  const [preview, setPreview] = useState<IncrementPreview | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [pendingDelete, setPendingDelete] = useState<Increment | null>(null);

  const edit = (draft: Draft | null, why: string | null = null) => {
    setEditing(draft);
    setPreview(null);
    setError(null);
    setNote(why);
  };

  const startNew = () =>
    edit({
      id: null,
      name: "",
      jql: jqlFor("Increment 1", settings.increments, settings.projects),
      startDate: new Date().toISOString().slice(0, 10),
      endDate: new Date(Date.now() + 90 * 86400_000).toISOString().slice(0, 10),
    });

  const run = async (label: string, task: () => Promise<void>) => {
    setBusy(label);
    setError(null);
    try {
      await task();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(null);
    }
  };

  const suggest = () =>
    run("suggest", async () => {
      const s = await api.suggestIncrement();
      if (!s) {
        setError(
          settings.boards.length === 0
            ? "Pick the team's boards first: the suggestion comes from their sprints."
            : "The selected boards have no running or upcoming sprints to suggest from.",
        );
        return;
      }
      edit(
        {
          id: null,
          name: s.name,
          jql: jqlFor(s.name, settings.increments, settings.projects),
          startDate: s.startDate,
          endDate: s.endDate,
        },
        `Suggested from the sprints ${s.sprints.join(", ")}. Check the JQL matches your plan, then Preview.`,
      );
    });

  const runPreview = (draft: Draft | null = editing) =>
    draft &&
    run("preview", async () => {
      setPreview(await api.previewIncrement(draft));
    });

  // Take the preview's suggested query and check it straight away.
  const takeJql = (jql: string) => {
    if (!editing) return;
    const draft = { ...editing, jql };
    setEditing(draft);
    void runPreview(draft);
  };

  const submit = async () => {
    if (!editing?.name || !editing.jql || !editing.startDate || !editing.endDate) return;
    setError(null);
    try {
      await save.mutateAsync(editing);
      edit(null);
    } catch (e) {
      setError(String(e));
    }
  };

  const remove = async () => {
    if (!pendingDelete) return;
    const id = pendingDelete.id;
    setPendingDelete(null);
    await api.deleteIncrement(id);
    qc.invalidateQueries({ queryKey: keys.settings });
  };

  return (
    <div className="card section">
      <h3>Increments</h3>
      {settings.increments.map((inc) => (
        <div key={inc.id} className="row" style={{ padding: "6px 0", gap: 10 }}>
          <strong>{inc.name}</strong>
          {inc.isActive && <span className="badge done">active</span>}
          <span className="faint">
            {inc.startDate} → {inc.endDate}
          </span>
          <span className="spacer" style={{ flex: 1 }} />
          <button className="btn secondary small" onClick={() => edit({ ...inc })}>
            Edit
          </button>
          <button
            className="btn secondary small"
            title="Start the next increment from this one: next name, renamed JQL, dates right after it"
            onClick={() => edit(cloneIncrement(inc), `Cloned from ${inc.name}. Adjust the dates if needed, then Preview.`)}
          >
            Clone
          </button>
          <button className="btn danger small" onClick={() => setPendingDelete(inc)}>
            Delete
          </button>
        </div>
      ))}
      {settings.increments.length === 0 && !editing && (
        <p className="muted">No increments yet — define one to start tracking.</p>
      )}

      {editing ? (
        <div className="mt">
          {note && <div className="notice-banner mb">{note}</div>}
          {error && <div className="error-banner">{error}</div>}
          <div className="form-grid">
            <label>Name</label>
            <input
              className="input"
              placeholder="Increment 25"
              value={editing.name}
              onChange={(e) => setEditing({ ...editing, name: e.target.value })}
            />
            <label>Epic JQL</label>
            <textarea
              className="textarea"
              value={editing.jql}
              onChange={(e) => setEditing({ ...editing, jql: e.target.value })}
            />
            <label>Start date</label>
            <input
              className="input"
              type="date"
              value={editing.startDate}
              onChange={(e) => setEditing({ ...editing, startDate: e.target.value })}
            />
            <label>End date</label>
            <input
              className="input"
              type="date"
              value={editing.endDate}
              onChange={(e) => setEditing({ ...editing, endDate: e.target.value })}
            />
          </div>

          {preview && <PreviewSummary preview={preview} onUseJql={takeJql} />}

          <div className="row mt">
            <button className="btn secondary" onClick={() => runPreview()} disabled={busy != null || !editing.jql}>
              {busy === "preview" ? "Checking Jira…" : "Preview"}
            </button>
            <button className="btn" onClick={submit} disabled={save.isPending}>
              Save increment
            </button>
            <button className="btn secondary" onClick={() => edit(null)}>
              Cancel
            </button>
          </div>
        </div>
      ) : (
        <div className="row mt">
          <button className="btn" onClick={suggest} disabled={busy != null}>
            {busy === "suggest" ? "Reading the boards…" : "Suggest from boards"}
          </button>
          <button className="btn secondary" onClick={startNew}>
            + Blank increment
          </button>
          {error && <span className="faint" style={{ color: "var(--warn)" }}>{error}</span>}
        </div>
      )}

      <ConfirmDialog
        open={!!pendingDelete}
        title="Delete increment?"
        message={
          <>
            Delete <strong>{pendingDelete?.name}</strong> and its cached data? This
            can't be undone, but you can recreate the increment and re-sync.
          </>
        }
        confirmLabel="Delete"
        danger
        onConfirm={remove}
        onCancel={() => setPendingDelete(null)}
      />
    </div>
  );
}

function PreviewSummary({ preview: p, onUseJql }: { preview: IncrementPreview; onUseJql: (jql: string) => void }) {
  const hint = p.planHint;
  const problems =
    p.epics === 0 ||
    p.childlessEpics.length > 0 ||
    p.droppedIssues > 0 ||
    p.sprints.length === 0 ||
    (hint != null && !hint.fieldInQuery);
  return (
    <div className={`${problems ? "notice-banner" : "card"} mt`} style={{ fontSize: 13 }}>
      <div>
        <strong>{p.epics}</strong> epic(s) · <strong>{p.childIssues}</strong> child issue(s)
        {p.notice && <em> · {p.notice}</em>}
      </div>
      {hint && <PlanHintNote hint={hint} epics={p.epics} onUseJql={onUseJql} />}
      {p.epicSample.length > 0 && (
        <div className="faint">e.g. {p.epicSample.map((e) => `${e.key} ${e.summary}`).join(" · ")}</div>
      )}
      {p.childlessEpics.length > 0 && (
        <div>
          {p.childlessEpics.length} epic(s) without child issues: {p.childlessEpics.slice(0, 8).join(", ")}
          {p.childlessEpics.length > 8 ? ", …" : ""}
        </div>
      )}
      {p.droppedIssues > 0 && (
        <div>
          {p.droppedIssues} issue(s) the children query returns don't belong to these epics (often sub-tasks) and
          will be skipped.
        </div>
      )}
      <div>
        Sprints ({p.sprintSource === "boards" ? "from the team boards" : "by sprint name"}):{" "}
        {p.sprints.length > 0 ? p.sprints.join(", ") : <strong>none found</strong>}
      </div>
      {p.otherEpics.length > 0 && !hint && (
        <div className="faint">
          The sprints also hold work from {p.otherEpics.length} epic(s) this query doesn't match:{" "}
          {keyList(p.otherEpics)}. That work counts as unplanned.
        </div>
      )}
    </div>
  );
}

/** Epics the query misses that name the increment in a version field. */
function PlanHintNote({ hint, epics, onUseJql }: { hint: PlanHint; epics: number; onUseJql: (jql: string) => void }) {
  if (hint.fieldInQuery) {
    return (
      <div>
        {hint.epics.length} epic(s) with work in these sprints have <code>{hint.clause}</code> but the query leaves
        them out ({keyList(hint.epics)}). Check the projects and other conditions in the query.
      </div>
    );
  }
  const better = hint.suggestedJql != null && (hint.suggestedEpics ?? 0) > epics;
  return (
    <div className="mt">
      <div>
        <strong>
          {hint.epics.length} epic(s) with work in these sprints are planned with {hint.field}
        </strong>
        , which this query doesn't look at ({keyList(hint.epics)}). Use <code>{hint.clause}</code> to pick them up.
      </div>
      {better && hint.suggestedJql && (
        <div className="row mt" style={{ gap: 10 }}>
          <code style={{ flex: 1 }}>{hint.suggestedJql}</code>
          <span className="faint">matches {hint.suggestedEpics} epic(s)</span>
          <button className="btn small" onClick={() => onUseJql(hint.suggestedJql!)}>
            Use this query
          </button>
        </div>
      )}
    </div>
  );
}

function keyList(keys: string[], max = 8): string {
  return keys.slice(0, max).join(", ") + (keys.length > max ? ", …" : "");
}
