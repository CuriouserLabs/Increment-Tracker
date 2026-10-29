// Share one team configuration: export it as JSON (no token, no Jira data)
// and import it on another machine.

import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";

import { api } from "@/api/client";

export function TransferSection() {
  const qc = useQueryClient();
  const [text, setText] = useState("");
  const [status, setStatus] = useState<string | null>(null);

  const exportSettings = async () => {
    try {
      const json = await api.exportSettings();
      setText(json);
      await navigator.clipboard.writeText(json);
      setStatus("Copied to the clipboard. Share it with your team; it holds no token.");
    } catch (e) {
      setStatus(String(e));
    }
  };

  const importSettings = async () => {
    try {
      const r = await api.importSettings(text);
      qc.invalidateQueries();
      setStatus(
        `Imported. ${r.incrementsAdded} increment(s) added, ${r.incrementsUpdated} updated.` +
          (r.connectionImported ? " Enter your personal access token under Connection to finish." : ""),
      );
    } catch (e) {
      setStatus(String(e));
    }
  };

  return (
    <div className="card section">
      <h3>Share settings</h3>
      <p className="muted">
        Export the whole setup — projects, boards, field mapping, done definition, thresholds and increments —
        so a teammate gets the same numbers. Tokens and cached Jira data are never included.
      </p>
      <textarea
        className="textarea"
        style={{ minHeight: 110 }}
        placeholder="Paste an exported configuration here to import it"
        value={text}
        onChange={(e) => setText(e.target.value)}
      />
      <div className="row mt">
        <button className="btn secondary" onClick={exportSettings}>
          Export and copy
        </button>
        <button className="btn" onClick={importSettings} disabled={!text.trim()}>
          Import
        </button>
        {status && <span className="faint">{status}</span>}
      </div>
    </div>
  );
}
