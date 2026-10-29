// Title row for an issue list, with "Open in Jira" for the whole list — the
// way to act on what the app shows (bulk-edit, assign, comment) in Jira.

import type { ReactNode } from "react";

import { useSettings } from "@/api/queries";
import { MAX_JQL_KEYS, openKeysInJira } from "@/lib/jira";

interface Props {
  title: ReactNode;
  keys: string[];
  color?: string;
}

export function ListHeader({ title, keys, color }: Props) {
  const { data: settings } = useSettings();
  return (
    <div className="list-head">
      <h3 style={{ color }}>{title}</h3>
      {keys.length > 0 && (
        <button
          className="btn secondary small no-print"
          title={keys.length > MAX_JQL_KEYS ? `Opens the first ${MAX_JQL_KEYS}` : `Opens these ${keys.length} issue(s) in Jira`}
          onClick={() => openKeysInJira(settings?.connection?.baseUrl, keys)}
        >
          Open in Jira ↗
        </button>
      )}
    </div>
  );
}
