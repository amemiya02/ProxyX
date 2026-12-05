import { ArrowUpCircle, Circle, Eraser, FileDown, ListFilter, Moon, Pause, PenLine, Search, Settings2, ShieldAlert, ShieldCheck, Shuffle, Sun, SunMoon, Waypoints, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { kindLabel } from "../lib/format";
import { mod, plural, useT, type Key } from "../lib/i18n";
import { useUpdater } from "../lib/updater";
import { sessions, useSessionsVersion, type KindFilter } from "../lib/sessions";
import { attempt, useUi } from "../lib/ui";
import { cx, IconButton } from "./ui";

const kindIds: KindFilter[] = ["all", "json", "doc", "js", "css", "img", "media", "ws", "error"];
const themeKey: Record<string, Key> = { system: "theme.system", light: "theme.light", dark: "theme.dark" };

/** Requests per quarter-second over the last half minute. */
function Pulse() {
  const t = useT();
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current!;
    const ctx = canvas.getContext("2d")!;
    const W = 112;
    const H = 22;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = W * dpr;
    canvas.height = H * dpr;
    ctx.scale(dpr, dpr);
    const BARS = 56;
    const draw = () => {
      const now = Date.now();
      const buckets = new Array<number>(BARS).fill(0);
      const span = 30_000;
      for (let i = sessions.recent.length - 1; i >= 0; i--) {
        const age = now - sessions.recent[i];
        if (age > span) break;
        if (age >= 0) buckets[BARS - 1 - Math.min(BARS - 1, Math.floor((age / span) * BARS))]++;
      }
      const peak = Math.max(4, ...buckets);
      const style = getComputedStyle(document.documentElement);
      ctx.clearRect(0, 0, W, H);
      for (let i = 0; i < BARS; i++) {
        const v = buckets[i];
        const h = v ? Math.max(2, (v / peak) * (H - 2)) : 1;
        ctx.fillStyle = v ? style.getPropertyValue("--accent") : style.getPropertyValue("--line-strong");
        ctx.globalAlpha = v ? 0.45 + 0.55 * (i / BARS) : 1;
        ctx.fillRect(i * 2, H - h, 1.25, h);
      }
      ctx.globalAlpha = 1;
    };
    draw();
    const timer = setInterval(draw, 250);
    return () => clearInterval(timer);
  }, []);
  return <canvas ref={ref} title={t("toolbar.pulse")} style={{ width: 112, height: 22 }} className="mx-1 hidden shrink-0 lg:block" />;
}

export function Toolbar() {
  useSessionsVersion();
  const t = useT();
  const { status, refreshStatus, open, compose, theme, setTheme } = useUi();
  const update = useUpdater((s) => (s.version && s.phase !== "idle" && s.phase !== "checking" ? s.version : null));
  const kinds = kindIds.map((id) => ({
    id,
    label: id === "all" ? t("kind.all") : id === "error" ? t("kind.errors") : kindLabel(id),
  }));
  const [text, setText] = useState(sessions.filter.text);
  const input = useRef<HTMLInputElement>(null);
  const recording = status?.recording ?? true;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key === "f") {
        e.preventDefault();
        input.current?.focus();
        input.current?.select();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const setFilterText = (v: string) => {
    setText(v);
    sessions.setFilter({ text: v });
  };
  const toggle = async (fn: () => Promise<unknown>, done?: string) => {
    await attempt(fn, done);
    await refreshStatus();
  };

  return (
    <header data-tauri-drag-region className="titlebar flex h-[52px] shrink-0 items-center gap-1.5 border-b border-line bg-panel px-3">
      <button
        type="button"
        onClick={() => toggle(() => api.setRecording(!recording))}
        title={recording ? t("toolbar.pause") : t("toolbar.resume")}
        className={cx(
          "flex h-7 shrink-0 items-center gap-1.5 rounded-md pr-2.5 pl-2 text-[12.5px] font-medium transition-colors",
          recording ? "bg-error/12 text-error hover:bg-error/20" : "bg-hover text-dim hover:text-fg",
        )}
      >
        {recording ? <Circle size={9} fill="currentColor" className="live" /> : <Pause size={12} fill="currentColor" />}
        {recording ? t("toolbar.recording") : t("toolbar.paused")}
      </button>
      <IconButton
        label={t("toolbar.clear", { mod })}
        onClick={() => {
          useUi.getState().select(null);
          void api.clear();
        }}
      >
        <Eraser size={15} />
      </IconButton>

      <div className="relative ml-1.5 min-w-[140px] flex-[3_1_240px] md:max-w-[400px]">
        <Search size={13} className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-faint" />
        <input
          ref={input}
          value={text}
          onChange={(e) => setFilterText(e.target.value)}
          onKeyDown={(e) => e.key === "Escape" && (setFilterText(""), e.currentTarget.blur())}
          placeholder={t("toolbar.filter")}
          spellCheck={false}
          className="field !h-7 !pr-7 !pl-7.5 font-mono !text-[12px]"
        />
        {text && (
          <button type="button" aria-label={t("toolbar.clearFilter")} onClick={() => setFilterText("")} className="absolute top-1/2 right-1.5 grid h-5 w-5 -translate-y-1/2 place-items-center rounded text-faint hover:text-fg">
            <X size={13} />
          </button>
        )}
      </div>

      <div className="ml-1 hidden items-center gap-px xl:flex" role="radiogroup" aria-label={t("toolbar.type")}>
        {kinds.map((k) => (
          <button
            key={k.id}
            type="button"
            role="radio"
            aria-checked={sessions.filter.kind === k.id}
            onClick={() => sessions.setFilter({ kind: k.id })}
            className={cx(
              "h-6.5 rounded-md px-2 text-[12px] transition-colors",
              sessions.filter.kind === k.id ? "bg-accent-soft font-medium text-accent" : "text-dim hover:bg-hover hover:text-fg",
            )}
          >
            {k.label}
          </button>
        ))}
      </div>
      <div className="xl:hidden">
        <label className="relative grid h-7 w-7 place-items-center rounded-md text-dim hover:bg-hover" title={t("toolbar.filterByType")}>
          <ListFilter size={15} className={sessions.filter.kind !== "all" ? "text-accent" : ""} />
          <select
            aria-label={t("toolbar.type")}
            value={sessions.filter.kind}
            onChange={(e) => sessions.setFilter({ kind: e.target.value as KindFilter })}
            className="absolute inset-0 opacity-0"
          >
            {kinds.map((k) => (
              <option key={k.id} value={k.id}>
                {k.label}
              </option>
            ))}
          </select>
        </label>
      </div>

      <div data-tauri-drag-region className="min-w-2 flex-[1_1_0] self-stretch" />
      <Pulse />

      {update && (
        <button
          type="button"
          onClick={() => open("update")}
          title={t("toolbar.update", { version: update })}
          aria-label={t("toolbar.update", { version: update })}
          className="flex h-7 shrink-0 items-center gap-1.5 rounded-md bg-accent px-2.5 text-[12.5px] font-medium text-accent-fg transition hover:brightness-110"
        >
          <ArrowUpCircle size={14} />
          <span className="hidden sm:inline">{t("toolbar.update", { version: update })}</span>
        </button>
      )}

      <button
        type="button"
        onClick={() => toggle(() => api.setSystemProxy(!status?.systemProxy), status?.systemProxy ? t("toast.proxyOff") : t("toast.proxyOn"))}
        title={status?.systemProxy ? t("toolbar.systemProxyOn") : t("toolbar.systemProxyOff")}
        className={cx(
          "flex h-7 shrink-0 items-center gap-1.5 rounded-md px-2.5 text-[12.5px] font-medium transition-colors",
          status?.systemProxy ? "bg-ok/14 text-ok hover:bg-ok/22" : "border border-line text-dim hover:border-line-strong hover:text-fg",
        )}
      >
        <Waypoints size={14} />
        <span className="hidden sm:inline">{t("toolbar.systemProxy")}</span>
        <span className={cx("h-1.5 w-1.5 rounded-full", status?.systemProxy ? "bg-ok" : "bg-faint")} />
      </button>
      <IconButton
        label={status?.certTrusted ? t("toolbar.certTrusted") : t("toolbar.certUntrusted")}
        onClick={() => open("settings")}
        className={status && !status.certTrusted ? "!text-redirect" : ""}
      >
        {status?.certTrusted ? <ShieldCheck size={16} /> : <ShieldAlert size={16} />}
      </IconButton>
      <span className="mx-0.5 h-4 w-px bg-line" />
      <IconButton label={t("toolbar.rules")} onClick={() => open("rules")}>
        <Shuffle size={15} />
      </IconButton>
      <IconButton label={t("toolbar.newRequest")} onClick={() => compose(null)}>
        <PenLine size={15} />
      </IconButton>
      <IconButton
        label={t("toolbar.exportHar")}
        onClick={() => attempt(() => api.exportHar(sessions.view), (n) => (n ? plural("toast.exported", n) : null))}
      >
        <FileDown size={15} />
      </IconButton>
      <IconButton
        label={t("toolbar.theme", { name: t(themeKey[theme]) })}
        onClick={() => setTheme(theme === "system" ? "light" : theme === "light" ? "dark" : "system")}
      >
        {theme === "system" ? <SunMoon size={15} /> : theme === "light" ? <Sun size={15} /> : <Moon size={15} />}
      </IconButton>
      <IconButton label={t("toolbar.settings")} onClick={() => open("settings")}>
        <Settings2 size={15} />
      </IconButton>
    </header>
  );
}
