// Team boards. An increment's sprints are the selected boards' sprints whose
// dates overlap the increment; without boards the sprint-name convention
// (Advanced) decides.

import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";

import { api } from "@/api/client";
import { keys } from "@/api/queries";
import type { BoardRef, SettingsView } from "@/api/types";

export function BoardsSection({ settings }: { settings: SettingsView }) {
  const qc = useQueryClient();
  const [enabled, setEnabled] = useState(false);
  const { data: boards = [], isFetching, error } = useQuery({
    queryKey: keys.boards,
    queryFn: api.listBoards,
    enabled,
  });
  const selected = new Set(settings.boards.map((b) => b.id));

  const toggle = async (board: BoardRef) => {
    const next = selected.has(board.id)
      ? settings.boards.filter((b) => b.id !== board.id)
      : [...settings.boards, board];
    await api.saveBoards(next);
    qc.invalidateQueries({ queryKey: keys.settings });
  };

  return (
    <div className="card section">
      <h3>Team boards</h3>
      <p className="muted">
        {settings.boards.length > 0
          ? `Sprints come from: ${settings.boards.map((b) => b.name).join(", ")}`
          : "No board selected — sprints are found through the sprint name pattern (Advanced)."}
      </p>
      <p className="faint">
        Each increment runs in the selected boards' sprints that overlap its dates. All work in
        those sprints is synced, including issues outside the increment's epics. Changes apply on
        the next sync.
      </p>
      {error != null && <div className="error-banner">{String(error)}</div>}
      {!enabled ? (
        <button className="btn secondary" onClick={() => setEnabled(true)}>
          Load boards from Jira
        </button>
      ) : isFetching ? (
        <p className="muted">Loading boards…</p>
      ) : boards.length === 0 ? (
        <p className="muted">No scrum boards found for the selected projects.</p>
      ) : (
        <div className="checks">
          {boards.map((b) => (
            <label key={b.id} className={`chip ${selected.has(b.id) ? "active" : ""}`}>
              <input
                type="checkbox"
                style={{ display: "none" }}
                checked={selected.has(b.id)}
                onChange={() => toggle(b)}
              />
              {b.name}
            </label>
          ))}
        </div>
      )}
    </div>
  );
}
