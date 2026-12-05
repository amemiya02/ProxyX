import { useVirtualizer } from "@tanstack/react-virtual";
import { memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { bytes, copy, duration, statusTone, time, typeLabel } from "../lib/format";
import { t as translate, useT } from "../lib/i18n";
import { sessions, useSessionsVersion } from "../lib/sessions";
import { FLAG, type Summary } from "../lib/types";
import { attempt, useUi } from "../lib/ui";
import { EmptyState } from "./EmptyState";
import { cx } from "./ui";

const ROW = 28;
const COLS = "grid grid-cols-[26px_58px_minmax(110px,0.8fr)_minmax(140px,2.2fr)_48px_66px_66px_70px] @4xl:grid-cols-[26px_58px_minmax(110px,0.8fr)_minmax(140px,2.2fr)_48px_66px_66px_70px_108px_150px] items-center";

const methodColor: Record<string, string> = {
  GET: "text-info",
  POST: "text-ok",
  PUT: "text-redirect",
  PATCH: "text-violet",
  DELETE: "text-error",
  CONNECT: "text-faint",
};

const toneText = { ok: "text-ok", redirect: "text-redirect", warn: "text-warn", error: "text-error", idle: "text-faint", info: "text-info" };
const toneBg = { ok: "bg-ok", redirect: "bg-redirect", warn: "bg-warn", error: "bg-error", idle: "bg-accent", info: "bg-info" };

interface Menu {
  x: number;
  y: number;
  row: Summary;
}

export function SessionTable() {
  useSessionsVersion();
  const t = useT();
  const selected = useUi((s) => s.selected);
  const select = useUi((s) => s.select);
  const scroller = useRef<HTMLDivElement>(null);
  const stick = useRef(true);
  const [menu, setMenu] = useState<Menu | null>(null);
  const ids = sessions.view;

  const virtual = useVirtualizer({
    count: ids.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW,
    overscan: 12,
  });

  // Follow new traffic while the user is at the bottom of the list.
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [ids.length]);

  // Keep the selected row on screen, including when the detail pane opens
  // and the list gets shorter.
  useEffect(() => {
    if (selected === null) return;
    stick.current = false;
    const at = sessions.view.indexOf(selected);
    if (at >= 0) requestAnimationFrame(() => virtual.scrollToIndex(at, { align: "auto" }));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selected]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement;
      const typing = target.matches("input, textarea, select") || target.closest("dialog");
      if ((e.metaKey || e.ctrlKey) && e.key === "k") {
        e.preventDefault();
        select(null);
        void api.clear();
        return;
      }
      if (typing) return;
      const list = sessions.view;
      const cur = useUi.getState().selected;
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        if (!list.length) return;
        e.preventDefault();
        const at = cur === null ? -1 : list.indexOf(cur);
        const next = e.key === "ArrowDown" ? Math.min(list.length - 1, at + 1) : at < 0 ? list.length - 1 : Math.max(0, at - 1);
        select(list[next]);
      } else if (e.key === "Escape") {
        select(null);
      } else if ((e.key === "Backspace" || e.key === "Delete") && cur !== null) {
        void api.remove([cur]);
        select(null);
      } else if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && cur !== null) {
        void attempt(() => api.replay(cur), translate("toast.resent"));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [select, virtual]);

  const items = virtual.getVirtualItems();
  // The waterfall shares one time axis across the rows currently on screen.
  let t0 = 0;
  let span = 1;
  if (items.length) {
    const first = sessions.rows.get(ids[items[0].index]);
    const now = Date.now();
    let end = 0;
    for (const it of items) {
      const r = sessions.rows.get(ids[it.index]);
      if (r) end = Math.max(end, r.duration >= 0 ? r.ts + r.duration : now);
    }
    t0 = first?.ts ?? 0;
    span = Math.max(1, end - t0);
  }

  return (
    <div className="@container flex h-full min-h-0 flex-col bg-panel">
      <div className={cx(COLS, "h-7 shrink-0 border-b border-line pr-2.5 text-[11.5px] font-medium text-faint")}>
        <span />
        <span>{t("table.method")}</span>
        <span>{t("table.host")}</span>
        <span>{t("table.path")}</span>
        <span>{t("table.status")}</span>
        <span>{t("table.type")}</span>
        <span className="text-right">{t("table.size")}</span>
        <span className="text-right">{t("table.time")}</span>
        <span className="hidden pl-4 @4xl:block">{t("table.started")}</span>
        <span className="hidden pl-3 @4xl:block">{t("table.waterfall")}</span>
      </div>
      <div
        ref={scroller}
        className="relative min-h-0 flex-1 overflow-y-auto"
        onScroll={(e) => {
          const el = e.currentTarget;
          stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < ROW * 2;
        }}
      >
        {ids.length === 0 ? (
          <EmptyState filtered={sessions.all.length > 0} />
        ) : (
          <div style={{ height: virtual.getTotalSize() }} className="relative">
            {items.map((it) => {
              const row = sessions.rows.get(ids[it.index]);
              if (!row) return null;
              return (
                <Row
                  key={row.id}
                  row={row}
                  top={it.start}
                  selected={row.id === selected}
                  t0={t0}
                  span={span}
                  onSelect={select}
                  onMenu={setMenu}
                />
              );
            })}
          </div>
        )}
      </div>
      {menu && <ContextMenu menu={menu} onClose={() => setMenu(null)} />}
    </div>
  );
}

interface RowProps {
  row: Summary;
  top: number;
  selected: boolean;
  t0: number;
  span: number;
  onSelect: (id: number) => void;
  onMenu: (m: Menu) => void;
}

const Row = memo(function Row({ row, top, selected, t0, span, onSelect, onMenu }: RowProps) {
  const t = useT();
  const tone = statusTone(row);
  const live = row.state === "pending" || row.state === "receiving";
  const failed = row.state === "failed";
  const elapsed = row.duration >= 0 ? row.duration : Date.now() - row.ts;
  const left = Math.min(98, Math.max(0, ((row.ts - t0) / span) * 100));
  const width = Math.max(1.5, Math.min(100 - left, (elapsed / span) * 100));
  return (
    <div
      role="row"
      aria-selected={selected}
      onMouseDown={(e) => e.button === 0 && onSelect(row.id)}
      onContextMenu={(e) => {
        e.preventDefault();
        onSelect(row.id);
        onMenu({ x: e.clientX, y: e.clientY, row });
      }}
      style={{ transform: `translateY(${top}px)`, height: ROW }}
      className={cx(
        COLS,
        "absolute inset-x-0 top-0 pr-2.5 text-[12.5px]",
        selected ? "bg-accent-soft shadow-[inset_2px_0_0_var(--accent)]" : "hover:bg-hover",
      )}
    >
      <span className="grid place-items-center">
        <span className={cx("h-1.5 w-1.5 rounded-full", toneBg[tone], live && "live")} />
      </span>
      <span className={cx("font-mono text-[11.5px] font-semibold", methodColor[row.method] ?? "text-dim")}>{row.method}</span>
      <span className={cx("truncate pr-3", failed ? "text-error" : "text-fg")}>{row.host}</span>
      <span className="flex min-w-0 items-center gap-1.5 pr-3">
        <span className={cx("truncate font-mono text-[12px]", failed ? "text-error/80" : "text-dim")}>{row.path || (failed ? row.error : "")}</span>
        {row.flags & FLAG.mocked ? <Tag tone="violet">{t("tag.mock")}</Tag> : row.flags & FLAG.blocked ? <Tag tone="error">{t("tag.blocked")}</Tag> : row.flags & FLAG.rule ? <Tag tone="violet">{t("tag.rule")}</Tag> : null}
        {row.flags & FLAG.replay ? <Tag tone="info">{t("tag.resent")}</Tag> : null}
        {row.flags & FLAG.websocket && row.msgs ? <Tag tone="accent">{row.msgs}</Tag> : null}
      </span>
      <span className={cx("num font-mono text-[12px] font-medium", toneText[tone])}>{failed ? t("table.fail") : row.status || "···"}</span>
      <span className="truncate text-dim">{typeLabel(row)}</span>
      <span className="num text-right text-dim">{row.resSize ? bytes(row.resSize) : ""}</span>
      <span className={cx("num text-right", elapsed > 1000 ? "text-redirect" : "text-dim")}>{row.duration >= 0 ? duration(row.duration) : ""}</span>
      <span className="num hidden pl-4 font-mono text-[11px] text-faint @4xl:block">{time(row.ts)}</span>
      <span className="relative hidden h-full pl-3 @4xl:block">
        <span className="absolute inset-y-0 right-0 left-3">
          <span
            className={cx("absolute top-1/2 h-[5px] -translate-y-1/2 rounded-full", toneBg[tone], live && "live")}
            style={{ left: `${left}%`, width: `${width}%`, opacity: live ? undefined : 0.85 }}
          />
        </span>
      </span>
    </div>
  );
});

function Tag({ tone, children }: { tone: "violet" | "error" | "info" | "accent"; children: React.ReactNode }) {
  const tones = { violet: "bg-violet/15 text-violet", error: "bg-error/15 text-error", info: "bg-info/15 text-info", accent: "bg-accent-soft text-accent" };
  return <span className={cx("num shrink-0 rounded px-1 text-[10.5px] leading-4 font-medium", tones[tone])}>{children}</span>;
}

function ContextMenu({ menu, onClose }: { menu: Menu; onClose: () => void }) {
  const t = useT();
  const { row } = menu;
  const compose = useUi((s) => s.compose);
  const url = `${row.scheme}://${row.host}${row.path}`;
  const tunnel = row.method === "CONNECT";
  useEffect(() => {
    const close = () => onClose();
    window.addEventListener("mousedown", close);
    window.addEventListener("blur", close);
    window.addEventListener("keydown", close);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("blur", close);
      window.removeEventListener("keydown", close);
    };
  }, [onClose]);
  const items: ([string, () => void, boolean?] | null)[] = [
    [t("menu.copyUrl"), () => void copy(url).then(() => useUi.getState().notify(t("toast.urlCopied")))],
    tunnel ? null : [t("menu.copyCurl"), () => void attempt(async () => copy(await api.curl(row.id)), t("toast.curlCopied"))],
    null,
    tunnel ? null : [t("menu.resend"), () => void attempt(() => api.replay(row.id), t("toast.resent"))],
    tunnel
      ? null
      : [
          t("menu.edit"),
          () =>
            void attempt(async () => {
              const [d, b] = await Promise.all([api.detail(row.id), api.body(row.id, "req")]);
              if (!d) throw new Error("@sessionGone");
              compose({
                method: d.method,
                url: d.url,
                headers: d.reqHeaders.filter(([k]) => !k.startsWith(":")).map(([k, v]) => `${k}: ${v}`).join("\n"),
                body: b.text ?? "",
              });
            }),
        ],
    [t("menu.onlyHost"), () => sessions.setFilter({ host: row.host })],
    [t("menu.bypass"), () => void attempt(async () => {
      const s = await api.getSettings();
      const host = row.host.replace(/:\d+$/, "");
      if (!s.bypass.includes(host)) await api.setSettings({ ...s, bypass: [...s.bypass, host] });
    }, t("toast.bypassAdded"))],
    null,
    [t("menu.delete"), () => (void api.remove([row.id]), useUi.getState().select(null)), true],
  ];
  const visible = items.filter((it, i) => it !== null || (i > 0 && items[i - 1] !== null));
  const x = Math.min(menu.x, window.innerWidth - 220);
  const y = Math.min(menu.y, window.innerHeight - visible.length * 28 - 16);
  return (
    <div
      role="menu"
      onMouseDown={(e) => e.stopPropagation()}
      style={{ left: x, top: y, boxShadow: "var(--shadow)" }}
      className="pop fixed z-50 w-[208px] rounded-lg bg-raised p-1"
    >
      {visible.map((it, i) =>
        it === null ? (
          <div key={i} className="mx-2 my-1 h-px bg-line" />
        ) : (
          <button
            key={i}
            role="menuitem"
            type="button"
            onClick={() => {
              it[1]();
              onClose();
            }}
            className={cx("flex h-7 w-full items-center rounded-md px-2.5 text-left text-[12.5px] hover:bg-accent hover:text-accent-fg", it[2] && "text-error")}
          >
            {it[0]}
          </button>
        ),
      )}
    </div>
  );
}
