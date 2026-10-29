import { useEffect } from "react";
import { Outlet, useNavigate } from "react-router-dom";

import { useSettings } from "@/api/queries";
import { useUiStore } from "@/store/ui";
import { Sidebar } from "./Sidebar";
import { TopBar } from "./TopBar";

export function Layout() {
  const { data: settings, isLoading } = useSettings();
  const { incrementId, setIncrementId } = useUiStore();
  const navigate = useNavigate();

  // Seed the selected increment from settings on first load, and move off
  // one that was deleted so nothing tries to show or sync it.
  useEffect(() => {
    if (!settings) return;
    if (incrementId != null && settings.increments.some((i) => i.id === incrementId)) return;
    const next = settings.activeIncrementId ?? settings.increments[0]?.id ?? null;
    if (next !== incrementId) setIncrementId(next);
  }, [incrementId, settings, setIncrementId]);

  // First run: no connection yet -> the setup guide.
  useEffect(() => {
    if (!isLoading && settings && !settings.connection) {
      navigate("/setup", { replace: true });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [isLoading, settings?.connection == null]);

  return (
    <div className="app-shell">
      <Sidebar />
      <div className="main">
        <TopBar />
        <main className="content">
          <Outlet />
        </main>
      </div>
    </div>
  );
}
