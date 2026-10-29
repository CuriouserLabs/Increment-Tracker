// Increment definition helpers — pure, so they can be tested.

import type { Increment, IncrementInput } from "@/api/types";

const DAY_MS = 86_400_000;

function addDays(iso: string, days: number): string {
  return new Date(new Date(`${iso}T00:00:00Z`).getTime() + days * DAY_MS).toISOString().slice(0, 10);
}

/** Bumps the last number: "Increment 25" → "Increment 26"; no number → " (next)". */
export function nextName(name: string): string {
  const m = /^(.*?)(\d+)(\D*)$/.exec(name);
  return m ? `${m[1]}${Number(m[2]) + 1}${m[3]}` : `${name} (next)`;
}

/**
 * The increment after `inc`: next name, the old name swapped for the new
 * one in the JQL, starting the day after it ends and lasting as long.
 */
export function cloneIncrement(inc: Increment): IncrementInput {
  const name = nextName(inc.name);
  const length = Math.round((Date.parse(inc.endDate) - Date.parse(inc.startDate)) / DAY_MS);
  const startDate = addDays(inc.endDate, 1);
  return {
    id: null,
    name,
    jql: inc.jql.split(inc.name).join(name),
    startDate,
    endDate: addDays(startDate, length),
  };
}

/** A JQL for a suggested increment: the latest one's, renamed; else a template. */
export function jqlFor(name: string, increments: Increment[], projects: string[]): string {
  const latest = [...increments].sort((a, b) => b.startDate.localeCompare(a.startDate))[0];
  if (latest && latest.jql.includes(latest.name)) return latest.jql.split(latest.name).join(name);
  return `project in (${projects.length ? projects.join(", ") : "ABC"}) AND fixVersion = "${name}"`;
}
