import { ArrowDown, ArrowUp, Copy, PenLine, RotateCw, X } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api } from "../lib/api";
import { b64ToBytes, bytes, copy, duration, statusText, statusTone, time } from "../lib/format";
import { localizeError, mod, useT } from "../lib/i18n";
import { useSession } from "../lib/sessions";
import { FLAG, type BodyView, type Detail, type Headers, type Summary, type WsMessage } from "../lib/types";
import { attempt, useUi } from "../lib/ui";
import { CodeView, HexView } from "./CodeView";
import { cx, Divider, IconButton, Tabs } from "./ui";

const toneText = { ok: "text-ok", redirect: "text-redirect", warn: "text-warn", error: "text-error", idle: "text-faint", info: "text-info" };

export function DetailPane({ id }: { id: number }) {
  const t = useT();
  const row = useSession(id);
  const [detail, setDetail] = useState<Detail | null>(null);
  const select = useUi((s) => s.select);
  const compose = useUi((s) => s.compose);
  const [split, setSplit] = useState(() => {
    const saved = Number(localStorage.getItem("proxyx.split.detail"));
    return saved >= 0.2 && saved <= 0.8 ? saved : 0.5;
  });

  // Refetch when the row moves on: a response head arrives, or it finishes.
  const stamp = row ? `${row.state}:${row.status}` : "gone";
  useEffect(() => {
    let live = true;
    void api.detail(id).then((d) => live && setDetail(d));
    return () => {
      live = false;
    };
  }, [id, stamp]);

  if (!row) {
    return <div className="grid h-full place-items-center bg-panel text-dim">{t("detail.removed")}</div>;
  }
  const d = detail?.id === id ? detail : null;
  const tone = statusTone(row);
  const url = d?.url ?? `${row.scheme}://${row.host}${row.path}`;
  const tunnel = row.method === "CONNECT";

  return (
    <section className="flex h-full min-h-0 flex-col bg-panel">
      <header className="flex h-10 shrink-0 items-center gap-2.5 border-b border-line pr-1.5 pl-3">
        <span className="font-mono text-[12px] font-semibold text-dim">{row.method}</span>
        <span className={cx("num font-mono text-[12px] font-semibold", toneText[tone])}>
          {row.state === "failed" ? t("detail.failed") : row.status ? `${row.status} ${statusText[row.status] ?? ""}` : t("detail.waiting")}
        </span>
        <span className="selectable min-w-0 flex-1 truncate font-mono text-[12px] text-fg" title={url}>
          {url}
        </span>
        <IconButton label={t("menu.copyUrl")} onClick={() => void copy(url).then(() => useUi.getState().notify(t("toast.urlCopied")))}>
          <Copy size={14} />
        </IconButton>
        {!tunnel && (
          <>
            <IconButton label={t("detail.resend", { mod })} onClick={() => attempt(() => api.replay(id), t("toast.resent"))}>
              <RotateCw size={14} />
            </IconButton>
            <IconButton
              label={t("menu.edit")}
              onClick={() =>
                attempt(async () => {
                  const b = await api.body(id, "req");
                  compose({
                    method: row.method,
                    url,
                    headers: (d?.reqHeaders ?? []).filter(([k]) => !k.startsWith(":")).map(([k, v]) => `${k}: ${v}`).join("\n"),
                    body: b.text ?? "",
                  });
                })
              }
            >
              <PenLine size={14} />
            </IconButton>
          </>
        )}
        <IconButton label={t("detail.close")} onClick={() => select(null)}>
          <X size={15} />
        </IconButton>
      </header>

      {row.error && (
        <p className="selectable shrink-0 border-b border-line bg-error/8 px-3 py-2 text-[12.5px] leading-snug text-error">{row.error}</p>
      )}

      <div className="flex min-h-0 flex-1" id="detail-columns">
        <div style={{ width: `${split * 100}%` }} className="min-w-0">
          <RequestSide row={row} detail={d} />
        </div>
        <Divider
          axis="x"
          onPointerDown={(e) => {
            // The split is a fraction of the pane, so it survives window resizes.
            e.preventDefault();
            const box = document.getElementById("detail-columns")!.getBoundingClientRect();
            let last = split;
            const move = (ev: PointerEvent) => {
              last = Math.min(0.8, Math.max(0.2, (ev.clientX - box.left) / box.width));
              setSplit(last);
            };
            const up = () => {
              window.removeEventListener("pointermove", move);
              window.removeEventListener("pointerup", up);
              localStorage.setItem("proxyx.split.detail", String(last));
            };
            window.addEventListener("pointermove", move);
            window.addEventListener("pointerup", up);
          }}
        />
        <div className="min-w-0 flex-1">
          <ResponseSide row={row} detail={d} />
        </div>
      </div>
    </section>
  );
}

function PaneHead({ title, children, meta }: { title: string; children: React.ReactNode; meta?: React.ReactNode }) {
  return (
    <div className="flex h-9 shrink-0 items-center gap-3 border-b border-line px-3">
      <span className="text-[12.5px] font-semibold">{title}</span>
      {children}
      <span className="flex-1" />
      <span className="num truncate text-[11.5px] text-faint">{meta}</span>
    </div>
  );
}

function RequestSide({ row, detail }: { row: Summary; detail: Detail | null }) {
  const t = useT();
  const [tab, setTab] = useState<"headers" | "query" | "body">("headers");
  const query = useMemo(() => {
    const q = row.path.split("?")[1];
    if (!q) return [] as Headers;
    return q.split("&").filter(Boolean).map((p): [string, string] => {
      const i = p.indexOf("=");
      const dec = (s: string) => {
        try {
          return decodeURIComponent(s.replace(/\+/g, " "));
        } catch {
          return s;
        }
      };
      return i < 0 ? [dec(p), ""] : [dec(p.slice(0, i)), dec(p.slice(i + 1))];
    });
  }, [row.path]);
  return (
    <div className="flex h-full min-h-0 flex-col">
      <PaneHead title={t("detail.request")} meta={row.reqSize ? bytes(row.reqSize) : detail?.reqVersion}>
        <Tabs
          value={tab}
          onChange={setTab}
          items={[
            { id: "headers", label: t("detail.headers"), badge: detail?.reqHeaders.length },
            { id: "query", label: t("detail.query"), badge: query.length },
            { id: "body", label: t("detail.body") },
          ]}
        />
      </PaneHead>
      <div className="min-h-0 flex-1">
        {tab === "headers" && <HeaderList headers={detail?.reqHeaders} empty={t("detail.noReqHeaders")} />}
        {tab === "query" && <HeaderList headers={query} empty={t("detail.noQuery")} />}
        {tab === "body" && <BodyPane id={row.id} side="req" stamp={`${row.state}:${row.reqSize}`} empty={t("detail.noReqBody")} />}
      </div>
    </div>
  );
}

function ResponseSide({ row, detail }: { row: Summary; detail: Detail | null }) {
  const t = useT();
  const ws = (row.flags & FLAG.websocket) !== 0;
  const [tab, setTab] = useState<"headers" | "body" | "messages" | "timing">(ws ? "messages" : "body");
  useEffect(() => setTab(ws ? "messages" : "body"), [row.id, ws]);
  const active = tab === "messages" && !ws ? "body" : tab;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <PaneHead title={t("detail.response")} meta={[row.resSize ? bytes(row.resSize) : "", row.duration >= 0 ? duration(row.duration) : ""].filter(Boolean).join("  ·  ")}>
        <Tabs
          value={active}
          onChange={setTab}
          items={[
            ...(ws ? [{ id: "messages" as const, label: t("detail.messages"), badge: row.msgs }] : []),
            { id: "body" as const, label: t("detail.body") },
            { id: "headers" as const, label: t("detail.headers"), badge: detail?.resHeaders.length },
            { id: "timing" as const, label: t("detail.timing") },
          ]}
        />
      </PaneHead>
      <div className="min-h-0 flex-1">
        {active === "headers" && <HeaderList headers={detail?.resHeaders} empty={row.status ? t("detail.noResHeaders") : t("detail.noResponse")} />}
        {active === "body" && (
          <BodyPane id={row.id} side="res" stamp={`${row.state}:${row.resSize}`} empty={row.state === "pending" ? t("detail.waitingBody") : row.state === "receiving" && !ws ? t("detail.bodyLater") : t("detail.noResBody")} />
        )}
        {active === "messages" && <Messages id={row.id} count={row.msgs} />}
        {active === "timing" && <TimingView row={row} detail={detail} />}
      </div>
    </div>
  );
}

function HeaderList({ headers, empty }: { headers: Headers | undefined; empty: string }) {
  if (!headers) return null;
  if (!headers.length) return <Hint>{empty}</Hint>;
  return (
    <div className="selectable h-full overflow-auto py-1.5">
      <table className="w-full border-separate border-spacing-0 font-mono text-[12px] leading-[1.55]">
        <tbody>
          {headers.map(([k, v], i) => (
            <tr key={i} className="align-top hover:bg-hover">
              <td className="w-px py-[3px] pr-4 pl-3 whitespace-nowrap text-info">{k}</td>
              <td className="py-[3px] pr-3 break-all text-fg">{v}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function Hint({ children }: { children: React.ReactNode }) {
  return <div className="grid h-full place-items-center p-6 text-center text-[12.5px] text-faint">{children}</div>;
}

function looksLikeJson(v: BodyView): boolean {
  if (v.mime.includes("json")) return true;
  const c = v.text?.trimStart()[0];
  return c === "{" || c === "[";
}

function BodyPane({ id, side, stamp, empty }: { id: number; side: "req" | "res"; stamp: string; empty: string }) {
  const t = useT();
  const [view, setView] = useState<BodyView | null>(null);
  const [pretty, setPretty] = useState(true);
  useEffect(() => {
    let live = true;
    setView(null);
    api.body(id, side).then((v) => live && setView(v), () => live && setView(null));
    return () => {
      live = false;
    };
  }, [id, side, stamp]);

  const formatted = useMemo(() => {
    if (!view?.text || !looksLikeJson(view) || view.text.length > 3_000_000) return null;
    try {
      return JSON.stringify(JSON.parse(view.text), null, 2);
    } catch {
      return null;
    }
  }, [view]);
  const binary = useMemo(() => (view?.kind === "binary" && view.base64 ? b64ToBytes(view.base64) : null), [view]);

  if (!view) return null;
  if (view.kind === "empty") return <Hint>{empty}</Hint>;
  const text = formatted && pretty ? formatted : view.text;
  const notes = [
    view.note ? localizeError(view.note) : null,
    view.truncated ? t("detail.truncated", { kept: bytes(view.decodedSize), full: bytes(view.size) }) : null,
    view.clipped ? t("detail.clipped") : null,
  ].filter(Boolean);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-7 shrink-0 items-center gap-2 border-b border-line px-3 text-[11.5px] text-faint">
        <span className="truncate">{view.mime || t("detail.unknownType")}</span>
        {view.encoding && <span className="rounded bg-raised px-1 font-mono text-[10.5px] text-dim shadow-[inset_0_0_0_1px_var(--line)]">{view.encoding}</span>}
        <span className="num">{bytes(view.decodedSize)}{view.encoding && view.size !== view.decodedSize ? ` ${t("detail.onWire", { size: bytes(view.size) })}` : ""}</span>
        <span className="flex-1" />
        {formatted && (
          <button type="button" onClick={() => setPretty(!pretty)} className="rounded px-1.5 py-0.5 text-dim hover:bg-hover hover:text-fg">
            {pretty ? t("detail.showRaw") : t("detail.format")}
          </button>
        )}
        {text !== undefined && (
          <button type="button" onClick={() => void copy(text).then(() => useUi.getState().notify(t("toast.bodyCopied")))} className="rounded px-1.5 py-0.5 text-dim hover:bg-hover hover:text-fg">
            {t("common.copy")}
          </button>
        )}
      </div>
      {notes.map((n, i) => (
        <p key={i} className="shrink-0 border-b border-line bg-redirect/8 px-3 py-1.5 text-[12px] text-redirect">{n}</p>
      ))}
      <div className="min-h-0 flex-1 py-1">
        {view.kind === "text" && text !== undefined && <CodeView text={text} json={!!formatted} />}
        {view.kind === "image" && (
          <div className="checker grid h-full place-items-center overflow-auto p-4">
            <img src={`data:${view.mime};base64,${view.base64}`} alt={t("detail.imageAlt")} className="max-h-full max-w-full rounded-sm object-contain shadow-lg" />
          </div>
        )}
        {binary && <HexView data={binary} />}
      </div>
    </div>
  );
}

function Messages({ id, count }: { id: number; count: number }) {
  const t = useT();
  const [list, setList] = useState<WsMessage[]>([]);
  const [open, setOpen] = useState<number | null>(null);
  useEffect(() => {
    setList([]);
    setOpen(null);
  }, [id]);
  useEffect(() => {
    let live = true;
    void api.wsMessages(id, list.length).then((more) => live && more.length && setList((cur) => (cur.length === list.length ? [...cur, ...more] : cur)));
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, count]);

  if (!list.length) return <Hint>{t("detail.noMessages")}</Hint>;
  return (
    <div className="h-full overflow-auto">
      {list.map((m, i) => {
        const expanded = open === i;
        const control = m.kind !== "text" && m.kind !== "binary";
        return (
          <div key={i} className="border-b border-line/70">
            <button type="button" onClick={() => setOpen(expanded ? null : i)} className={cx("flex h-7 w-full items-center gap-2 px-3 text-left hover:bg-hover", expanded && "bg-hover")}>
              {m.out ? <ArrowUp size={13} className="shrink-0 text-ok" aria-label={t("detail.sent")} /> : <ArrowDown size={13} className="shrink-0 text-info" aria-label={t("detail.received")} />}
              <span className={cx("min-w-0 flex-1 truncate font-mono text-[12px]", control ? "text-faint" : "text-fg")}>
                {control ? `${m.kind}${m.data ? ` ${m.data}` : ""}` : m.kind === "binary" ? t("detail.binaryMessage") : m.data}
              </span>
              <span className="num shrink-0 text-[11px] text-faint">{bytes(m.size)}</span>
              <span className="num w-16 shrink-0 text-right font-mono text-[11px] text-faint">+{duration(m.t)}</span>
            </button>
            {expanded && !control && (
              <div className="h-56 border-t border-line/70 bg-bg py-1">
                {m.kind === "binary" ? <HexView data={b64ToBytes(m.data)} /> : <MessageText text={m.data} />}
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}

function MessageText({ text }: { text: string }) {
  const formatted = useMemo(() => {
    try {
      return JSON.stringify(JSON.parse(text), null, 2);
    } catch {
      return null;
    }
  }, [text]);
  return <CodeView text={formatted ?? text} json={!!formatted} />;
}

function TimingView({ row, detail }: { row: Summary; detail: Detail | null }) {
  const t = useT();
  if (!detail) return null;
  const tm = detail.timing;
  const setup = (tm.dns ?? 0) + (tm.connect ?? 0) + (tm.tls ?? 0);
  const phases = [
    { label: t("timing.dns"), ms: tm.dns, color: "bg-info" },
    { label: t("timing.connect"), ms: tm.connect, color: "bg-redirect" },
    { label: t("timing.tls"), ms: tm.tls, color: "bg-violet" },
    { label: t("timing.wait"), ms: tm.wait === null ? null : Math.max(0, tm.wait - setup), color: "bg-ok" },
    { label: t("timing.download"), ms: tm.receive, color: "bg-accent" },
  ];
  const total = Math.max(1, phases.reduce((a, p) => a + (p.ms ?? 0), 0));
  let offset = 0;
  const reused = tm.wait !== null && tm.connect === null && row.method !== "CONNECT";
  const facts: [string, string | null | undefined][] = [
    [t("timing.started"), time(row.ts)],
    [t("timing.total"), row.duration >= 0 ? duration(row.duration) : t("timing.inProgress")],
    [t("timing.server"), detail.remoteAddr],
    [t("timing.protocol"), [detail.resVersion || row.proto, detail.tls?.version].filter(Boolean).join(", ")],
    [t("timing.cipher"), detail.tls?.cipher],
    [t("timing.client"), detail.clientAddr],
    [t("timing.rule"), detail.rule],
  ];
  return (
    <div className="selectable h-full overflow-auto p-4">
      <div className="space-y-2">
        {phases.map((p) => {
          const start = offset;
          offset += p.ms ?? 0;
          return (
            <div key={p.label} className="grid grid-cols-[130px_1fr_64px] items-center gap-3 text-[12.5px]">
              <span className={p.ms === null ? "text-faint" : "text-dim"}>{p.label}</span>
              <span className="relative h-2 rounded-full bg-raised shadow-[inset_0_0_0_1px_var(--line)]">
                {p.ms !== null && (
                  <span className={cx("absolute inset-y-0 rounded-full", p.color)} style={{ left: `${(start / total) * 100}%`, width: `max(3px, ${(p.ms / total) * 100}%)` }} />
                )}
              </span>
              <span className="num text-right font-mono text-[12px] text-fg">{p.ms === null ? "" : duration(p.ms)}</span>
            </div>
          );
        })}
      </div>
      {reused && <p className="mt-3 text-[12px] text-faint">{t("timing.reused")}</p>}
      <dl className="mt-5 grid grid-cols-[130px_1fr] gap-x-3 gap-y-1.5 border-t border-line pt-4 text-[12.5px]">
        {facts.filter(([, v]) => v).map(([k, v]) => (
          <div key={k} className="contents">
            <dt className="text-dim">{k}</dt>
            <dd className="num m-0 font-mono text-[12px] break-all text-fg">{v}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
}
