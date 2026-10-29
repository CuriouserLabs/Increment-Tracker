// Epics table in Jira rank order: the delivery board's columns for every
// epic (removed-from-plan ones last), plus spill. Filters as visible chips.

import { useMemo } from "react";
import { useNavigate } from "react-router-dom";

import { useEpics } from "@/api/queries";
import type { EpicListRow } from "@/api/types";
import { Badge } from "@/components/Badge";
import { DataTable, type Column } from "@/components/DataTable";
import { FilterChips } from "@/components/FilterChips";
import { epicColumns } from "@/features/home/DeliveryBoard";
import { useUiStore } from "@/store/ui";

export function EpicsPage() {
  const { incrementId, epicFilters, setEpicFilters } = useUiStore();
  const { data: rows = [], isLoading, error } = useEpics(incrementId);
  const navigate = useNavigate();

  const owners = useMemo(
    () => [...new Set(rows.map((r) => r.epic.owner).filter((o): o is string => !!o))].sort(),
    [rows],
  );

  const risky = (r: EpicListRow) => r.delivery?.status === "at_risk" || r.delivery?.status === "off_track";
  const filtered = rows.filter((r) => {
    if (epicFilters.atRiskOnly && !risky(r)) return false;
    if (epicFilters.spilledOnly && r.spillCount === 0) return false;
    if (epicFilters.owner && r.epic.owner !== epicFilters.owner) return false;
    return true;
  });

  const columns: Column<EpicListRow>[] = [
    ...epicColumns(),
    {
      key: "spill",
      header: "Spill",
      width: "90px",
      render: (r) => (r.spillCount > 0 ? <Badge kind="spill" label={`${r.spillCount}`} /> : null),
    },
  ];

  if (isLoading) return <div className="empty">Loading epics…</div>;
  if (error) return <div className="error-banner">{String(error)}</div>;

  return (
    <div>
      <h1 className="page-title">Epics</h1>
      <div className="row mb" style={{ flexWrap: "wrap" }}>
        <FilterChips
          options={[
            { id: "atRisk", label: "⚠ At risk or off track", active: epicFilters.atRiskOnly },
            { id: "spilled", label: "⮔ Spilled only", active: epicFilters.spilledOnly },
          ]}
          onToggle={(id) =>
            id === "atRisk"
              ? setEpicFilters({ atRiskOnly: !epicFilters.atRiskOnly })
              : setEpicFilters({ spilledOnly: !epicFilters.spilledOnly })
          }
        />
        <select
          className="select"
          value={epicFilters.owner ?? ""}
          onChange={(e) => setEpicFilters({ owner: e.target.value || null })}
        >
          <option value="">All owners</option>
          {owners.map((o) => (
            <option key={o} value={o}>
              {o}
            </option>
          ))}
        </select>
      </div>
      <div className="card" style={{ padding: 0 }}>
        <DataTable
          columns={columns}
          rows={filtered}
          rowKey={(r) => r.epic.key}
          onRowClick={(r) => navigate(`/epics/${r.epic.key}`)}
          emptyMessage="No epics match the current filters. Sync the increment or adjust filters."
        />
      </div>
    </div>
  );
}
