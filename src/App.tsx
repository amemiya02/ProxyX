import { useEffect, useRef } from "react";
import { ComposeDialog } from "./components/ComposeDialog";
import { DetailPane } from "./components/DetailPane";
import { RulesDialog } from "./components/RulesDialog";
import { SessionTable } from "./components/SessionTable";
import { SettingsDialog } from "./components/SettingsDialog";
import { Sidebar } from "./components/Sidebar";
import { StatusBar } from "./components/StatusBar";
import { Toolbar } from "./components/Toolbar";
import { UpdateDialog } from "./components/UpdateDialog";
import { cx, Divider, useSplit } from "./components/ui";
import { startSessions } from "./lib/sessions";
import { useUi } from "./lib/ui";
import { startUpdater } from "./lib/updater";

export function App() {
  const selected = useUi((s) => s.selected);
  const dialog = useUi((s) => s.dialog);
  const toast = useUi((s) => s.toast);
  const refreshStatus = useUi((s) => s.refreshStatus);
  const [sidebar, onSidebar] = useSplit("sidebar", 216, 150, 380, "x");
  const [detail, onDetail] = useSplit("detailHeight", 380, 160, 900, "y", true);

  useEffect(() => {
    startSessions();
    startUpdater();
    void refreshStatus();
    // Trust and system-proxy state can change outside the app.
    const timer = setInterval(refreshStatus, 5000);
    const onFocus = () => void refreshStatus();
    window.addEventListener("focus", onFocus);
    return () => {
      clearInterval(timer);
      window.removeEventListener("focus", onFocus);
    };
  }, [refreshStatus]);

  return (
    <div className="flex h-full flex-col">
      <Toolbar />
      <div className="flex min-h-0 flex-1">
        <div style={{ width: sidebar }} className="hidden shrink-0 md:block">
          <Sidebar />
        </div>
        <div className="hidden md:block">
          <Divider axis="x" onPointerDown={onSidebar} />
        </div>
        <main className="flex min-w-0 flex-1 flex-col">
          <div className="min-h-0 flex-1">
            <SessionTable />
          </div>
          {selected !== null && (
            <>
              <Divider axis="y" onPointerDown={onDetail} />
              <div style={{ height: detail }} className="max-h-[75%] shrink-0">
                <DetailPane id={selected} />
              </div>
            </>
          )}
        </main>
      </div>
      <StatusBar />

      {dialog === "rules" && <RulesDialog />}
      {dialog === "settings" && <SettingsDialog />}
      {dialog === "compose" && <ComposeDialog />}
      {dialog === "update" && <UpdateDialog />}

      {toast && <Toast key={toast.text} text={toast.text} error={toast.tone === "error"} />}
    </div>
  );
}

/** Shown in the top layer so it stays above an open dialog. */
function Toast({ text, error }: { text: string; error: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    ref.current?.showPopover?.();
  }, []);
  return (
    <div
      ref={ref}
      popover="manual"
      role="status"
      style={{ boxShadow: "var(--shadow)" }}
      className={cx(
        "pop selectable fixed inset-auto bottom-10 left-1/2 m-0 max-w-[560px] -translate-x-1/2 rounded-lg border-0 bg-raised px-3.5 py-2 text-[12.5px]",
        error ? "text-error" : "text-fg",
      )}
    >
      {text}
    </div>
  );
}
