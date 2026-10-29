// Jira deep links: the app never re-implements Jira's issue view — the
// deepest drill-down level is always "Open in Jira".

import { openUrl } from "@tauri-apps/plugin-opener";

export function openInJira(baseUrl: string | undefined, issueKey: string) {
  if (!baseUrl) return;
  void openUrl(`${baseUrl.replace(/\/$/, "")}/browse/${issueKey}`);
}

/** Longer key lists make URLs some proxies reject. */
export const MAX_JQL_KEYS = 100;

/** Jira issue search for these keys (the first MAX_JQL_KEYS). */
export function jqlSearchUrl(baseUrl: string, keys: string[]): string {
  const jql = `key in (${keys.slice(0, MAX_JQL_KEYS).join(", ")}) ORDER BY Rank`;
  return `${baseUrl.replace(/\/$/, "")}/issues/?jql=${encodeURIComponent(jql)}`;
}

export function openKeysInJira(baseUrl: string | undefined, keys: string[]) {
  if (!baseUrl || keys.length === 0) return;
  void openUrl(jqlSearchUrl(baseUrl, keys));
}
