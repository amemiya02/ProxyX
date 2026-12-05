import { bytes } from "../lib/format";
import { num, plural, rich, useT } from "../lib/i18n";
import { sessions, useSessionsVersion } from "../lib/sessions";
import { useUi } from "../lib/ui";
import { cx } from "./ui";

export function StatusBar() {
  useSessionsVersion();
  const t = useT();
  const status = useUi((s) => s.status);
  const open = useUi((s) => s.open);
  const shown = sessions.view.length;
  const total = sessions.all.length;
  return (
    <footer className="num flex h-[26px] shrink-0 items-center gap-4 border-t border-line bg-panel px-3 text-[11.5px] text-dim">
      <button type="button" onClick={() => open("settings")} className="flex items-center gap-1.5 hover:text-fg">
        <span className={cx("h-1.5 w-1.5 rounded-full", status?.listening ? "bg-ok" : "bg-error")} />
        {status === null ? t("status.starting") : status.listening ? (
          <span>{rich("status.listening", { addr: <span className="font-mono text-fg">127.0.0.1:{status.port}</span> })}</span>
        ) : (
          <span className="text-error">{t("status.notListening", { reason: status.error ?? t("status.portUnavailable") })}</span>
        )}
      </button>
      <span className="flex-1" />
      <span>{shown === total ? plural("status.sessions", total) : t("status.sessionsOf", { shown: num(shown), total: num(total) })}</span>
      <span>{t("status.transferred", { size: bytes(sessions.totalBytes) })}</span>
    </footer>
  );
}
