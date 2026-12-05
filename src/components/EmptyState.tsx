import { Check } from "lucide-react";
import { api } from "../lib/api";
import { copy } from "../lib/format";
import { rich, useT } from "../lib/i18n";
import { sessions } from "../lib/sessions";
import { attempt, useUi } from "../lib/ui";
import { Button, cx } from "./ui";

export function EmptyState({ filtered }: { filtered: boolean }) {
  const t = useT();
  const status = useUi((s) => s.status);
  const refresh = useUi((s) => s.refreshStatus);
  if (filtered) {
    return (
      <div className="grid h-full place-items-center p-8 text-center">
        <div>
          <p className="text-[14px] font-medium">{t("empty.filteredTitle")}</p>
          <p className="mt-1 text-dim">{t("empty.filteredText")}</p>
          <Button className="mt-4" onClick={() => sessions.setFilter({ text: "", kind: "all", host: null })}>
            {t("empty.showAll")}
          </Button>
        </div>
      </div>
    );
  }
  const port = status?.port ?? 9090;
  const sample = `curl -x http://127.0.0.1:${port} https://example.com`;
  const run = async (fn: () => Promise<unknown>, done: string) => {
    await attempt(fn, done);
    await refresh();
  };
  return (
    <div className="grid h-full place-items-center overflow-auto p-8">
      <div className="w-full max-w-[520px]">
        <h1 className="text-[22px] leading-tight font-semibold tracking-[-0.02em]">{t("empty.title")}</h1>
        <p className="mt-1.5 text-[13.5px] text-dim">
          {rich("empty.intro", { addr: <span className="font-mono text-fg">127.0.0.1:{port}</span> })}
        </p>
        <ol className="mt-6 space-y-2.5">
          <Step
            n={1}
            done={!!status?.certTrusted}
            title={t("empty.trustTitle")}
            text={t("empty.trustText")}
            action={<Button variant={status?.certTrusted ? "secondary" : "primary"} disabled={status?.certTrusted} onClick={() => run(api.trustCert, t("toast.certTrusted"))}>{status?.certTrusted ? t("empty.trusted") : t("empty.trust")}</Button>}
          />
          <Step
            n={2}
            done={!!status?.systemProxy}
            title={t("empty.routeTitle")}
            text={t("empty.routeText")}
            action={<Button variant={status?.systemProxy ? "secondary" : "primary"} onClick={() => run(() => api.setSystemProxy(!status?.systemProxy), status?.systemProxy ? t("toast.proxyOff") : t("toast.proxyOn"))}>{status?.systemProxy ? t("empty.turnOff") : t("empty.turnOn")}</Button>}
          />
        </ol>
        <div className="mt-5 flex items-center gap-2 rounded-lg border border-line bg-bg py-1.5 pr-1.5 pl-3">
          <code className="selectable min-w-0 flex-1 truncate font-mono text-[12px] text-dim">{sample}</code>
          <Button variant="ghost" onClick={() => void copy(sample).then(() => useUi.getState().notify(t("toast.commandCopied")))}>
            {t("common.copy")}
          </Button>
        </div>
      </div>
    </div>
  );
}

function Step({ n, done, title, text, action }: { n: number; done: boolean; title: string; text: string; action: React.ReactNode }) {
  return (
    <li className="flex items-center gap-3.5 rounded-lg border border-line bg-bg p-3.5">
      <span className={cx("num grid h-6 w-6 shrink-0 place-items-center rounded-full text-[12px] font-semibold", done ? "bg-ok/15 text-ok" : "bg-raised text-dim shadow-[inset_0_0_0_1px_var(--line)]")}>
        {done ? <Check size={13} strokeWidth={3} /> : n}
      </span>
      <div className="min-w-0 flex-1">
        <p className="font-medium">{title}</p>
        <p className="mt-0.5 text-[12.5px] leading-snug text-dim">{text}</p>
      </div>
      {action}
    </li>
  );
}
