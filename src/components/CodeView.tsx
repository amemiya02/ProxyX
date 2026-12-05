import { useVirtualizer } from "@tanstack/react-virtual";
import { useMemo, useRef, type ReactNode } from "react";
import { num, useT } from "../lib/i18n";

const LINE = 19;
/** Longer lines (minified bundles) are cut so one row cannot stall layout. */
const MAX_LINE = 4000;

const jsonToken = /("(?:[^"\\]|\\.)*")(\s*:)?|\b(true|false|null)\b|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/g;

function highlightJson(line: string): ReactNode {
  const out: ReactNode[] = [];
  let last = 0;
  let key = 0;
  for (const m of line.matchAll(jsonToken)) {
    if (m.index > last) out.push(line.slice(last, m.index));
    if (m[1] && m[2]) {
      out.push(<span key={key++} className="text-info">{m[1]}</span>, m[2]);
    } else if (m[1]) {
      out.push(<span key={key++} className="text-ok">{m[1]}</span>);
    } else if (m[3]) {
      out.push(<span key={key++} className="text-violet">{m[0]}</span>);
    } else {
      out.push(<span key={key++} className="text-redirect">{m[0]}</span>);
    }
    last = m.index + m[0].length;
  }
  if (last < line.length) out.push(line.slice(last));
  return out;
}

function Lines({ count, render, gutter }: { count: number; render: (i: number) => ReactNode; gutter: (i: number) => string }) {
  const scroller = useRef<HTMLDivElement>(null);
  const virtual = useVirtualizer({ count, getScrollElement: () => scroller.current, estimateSize: () => LINE, overscan: 20 });
  const items = virtual.getVirtualItems();
  const top = items[0]?.start ?? 0;
  const bottom = virtual.getTotalSize() - (items.at(-1)?.end ?? 0);
  const gutterWidth = `${gutter(count - 1).length + 1}ch`;
  return (
    <div ref={scroller} className="selectable h-full overflow-auto font-mono text-[12px]">
      {/* Rows stay in normal flow so the pane scrolls sideways to the widest visible line. */}
      <div style={{ paddingTop: top, paddingBottom: bottom }} className="w-max min-w-full py-0">
        {items.map((it) => (
          <div key={it.index} style={{ height: LINE, lineHeight: `${LINE}px` }} className="flex whitespace-pre pr-4">
            <span style={{ width: gutterWidth }} className="num sticky left-0 mr-3 shrink-0 bg-panel pl-3 text-right text-faint select-none">
              {gutter(it.index)}
            </span>
            <span>{render(it.index)}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

export function CodeView({ text, json }: { text: string; json: boolean }) {
  const t = useT();
  const lines = useMemo(() => text.split("\n"), [text]);
  return (
    <Lines
      count={lines.length}
      gutter={(i) => String(i + 1)}
      render={(i) => {
        const raw = lines[i];
        const line = raw.length > MAX_LINE ? `${raw.slice(0, MAX_LINE)} … ${t("detail.moreChars", { n: num(raw.length - MAX_LINE) })}` : raw;
        return json ? highlightJson(line) : line;
      }}
    />
  );
}

export function HexView({ data }: { data: Uint8Array }) {
  const rows = Math.ceil(data.length / 16);
  return (
    <Lines
      count={rows}
      gutter={(i) => (i * 16).toString(16).padStart(6, "0")}
      render={(i) => {
        const slice = data.subarray(i * 16, i * 16 + 16);
        let hex = "";
        let ascii = "";
        for (let j = 0; j < 16; j++) {
          if (j < slice.length) {
            const b = slice[j];
            hex += b.toString(16).padStart(2, "0") + (j === 7 ? "  " : " ");
            ascii += b >= 32 && b < 127 ? String.fromCharCode(b) : "·";
          } else {
            hex += j === 7 ? "    " : "   ";
          }
        }
        return (
          <>
            <span className="text-fg">{hex}</span>
            <span className="ml-2 text-dim">{ascii}</span>
          </>
        );
      }}
    />
  );
}
