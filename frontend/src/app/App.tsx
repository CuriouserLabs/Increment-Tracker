import { Navigate, Route, Routes } from "react-router-dom";

import { ChangesPage } from "@/features/changes/ChangesPage";
import { EpicDetailPage } from "@/features/epics/EpicDetailPage";
import { EpicsPage } from "@/features/epics/EpicsPage";
import { FlowPage } from "@/features/flow/FlowPage";
import { HealthPage } from "@/features/health/HealthPage";
import { HomePage } from "@/features/home/HomePage";
import { PlanPage } from "@/features/plan/PlanPage";
import { ScopePage } from "@/features/scope/ScopePage";
import { SetupPage } from "@/features/setup/SetupPage";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { SprintDetailPage } from "@/features/sprints/SprintDetailPage";
import { SprintsPage } from "@/features/sprints/SprintsPage";
import { Layout } from "./Layout";

export function App() {
  return (
    <Routes>
      <Route element={<Layout />}>
        <Route index element={<HomePage />} />
        <Route path="epics" element={<EpicsPage />} />
        <Route path="epics/:epicKey" element={<EpicDetailPage />} />
        <Route path="plan" element={<PlanPage />} />
        <Route path="sprints" element={<SprintsPage />} />
        <Route path="sprints/:sprintId" element={<SprintDetailPage />} />
        {/* Spillover is a tab of Sprints now. */}
        <Route path="spillover" element={<Navigate to="/sprints?tab=spillover" replace />} />
        <Route path="scope" element={<ScopePage />} />
        <Route path="blockers" element={<FlowPage />} />
        <Route path="changes" element={<ChangesPage />} />
        <Route path="health" element={<HealthPage />} />
        <Route path="settings" element={<SettingsPage />} />
        <Route path="setup" element={<SetupPage />} />
        <Route path="*" element={<Navigate to="/" replace />} />
      </Route>
    </Routes>
  );
}
