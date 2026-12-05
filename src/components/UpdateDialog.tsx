import { bytes } from "../lib/format";
import { useT } from "../lib/i18n";
import { useUi } from "../lib/ui";
import { useUpdater } from "../lib/updater";
import { Button, Modal } from "./ui";

export function UpdateDialog() {
  const t = useT();
  const open = useUi((s) => s.open);
  const { phase, version, current, notes, done, total, error, install } = useUpdater();
  const busy = phase === "downloading" || phase === "installing" || phase === "restarting";
  const fraction = phase === "downloading" ? (total ? Math.min(1, done / total) : null) : busy ? 1 : 0;

  return (
    <Modal
      title={t("update.title")}
      width={520}
      // Closing only hides the window; a download in progress carries on.
      onClose={() => open(null)}
      footer={
        <>
          <Button variant="ghost" onClick={() => open(null)}>
            {t("update.later")}
          </Button>
          <Button variant="primary" disabled={busy || !version} onClick={() => void install()}>
            {phase === "error" ? t("update.retry") : t("update.install")}
          </Button>
        </>
      }
    >
      <div className="p-5">
        <p className="num text-[15px] font-semibold tracking-[-0.01em]">{t("update.available", { version: version ?? "" })}</p>
        <p className="num mt-1 text-[12.5px] text-dim">{t("update.current", { version: current })}</p>

        {notes && (
          <>
            <h3 className="mt-5 mb-1.5 text-[12.5px] font-medium">{t("update.notes")}</h3>
            <div className="selectable max-h-52 overflow-auto rounded-lg border border-line bg-bg px-3.5 py-3 text-[12.5px] leading-relaxed whitespace-pre-wrap text-dim">
              {notes}
            </div>
          </>
        )}

        {busy && (
          <div className="mt-5" role="status">
            <div className="h-1.5 overflow-hidden rounded-full bg-raised shadow-[inset_0_0_0_1px_var(--line)]">
              <div
                className={fraction === null ? "live h-full w-full bg-accent" : "h-full bg-accent transition-[width] duration-150"}
                style={fraction === null ? undefined : { width: `${fraction * 100}%` }}
              />
            </div>
            <p className="num mt-2 text-[12px] text-dim">
              {phase === "downloading"
                ? total
                  ? t("update.downloading", { done: bytes(done), total: bytes(total) })
                  : t("update.downloadingUnknown", { done: bytes(done) })
                : phase === "installing"
                  ? t("update.installing")
                  : t("update.restarting")}
            </p>
          </div>
        )}

        {phase === "error" && error && (
          <p className="selectable mt-5 rounded-lg bg-error/8 px-3.5 py-2.5 text-[12.5px] leading-snug text-error">{t("update.failed", { reason: error })}</p>
        )}
      </div>
    </Modal>
  );
}
