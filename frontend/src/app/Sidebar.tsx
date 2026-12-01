import { NavLink } from "react-router-dom";

import { useUiStore } from "@/store/ui";

const ITEMS = [
  { to: "/", glyph: "◧", label: "Home", end: true },
  { to: "/epics", glyph: "▤", label: "Epics" },
  { to: "/plan", glyph: "▭", label: "Epic plan" },
  { to: "/sprints", glyph: "▥", label: "Sprints" },
  { to: "/scope", glyph: "⇅", label: "Scope" },
  { to: "/blockers", glyph: "⛔", label: "Blockers" },
  { to: "/changes", glyph: "◷", label: "What changed" },
  { to: "/health", glyph: "✚", label: "Data health" },
  { to: "/settings", glyph: "⚙", label: "Settings" },
];

export function Sidebar() {
  // Planner edits survive leaving the page; the dot says some aren't saved.
  const unsavedPlan = useUiStore((s) =>
    s.incrementId != null ? Object.keys(s.planDrafts[s.incrementId] ?? {}).length > 0 : false,
  );
  return (
    <nav className="sidebar">
      <div className="brand">
        Increment <span>Tracker</span>
      </div>
      {ITEMS.map((item) => (
        <NavLink
          key={item.to}
          to={item.to}
          end={item.end}
          className={({ isActive }) => `nav-item ${isActive ? "active" : ""}`}
        >
          <span className="glyph">{item.glyph}</span>
          {item.label}
          {item.to === "/plan" && unsavedPlan && (
            <span className="nav-dot" title="Unsaved plan changes">
              ●
            </span>
          )}
        </NavLink>
      ))}
    </nav>
  );
}
