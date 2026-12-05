import { t } from "./i18n";
import { FLAG, type Summary } from "./types";

export function bytes(n: number): string {
  if (n < 1000) return `${n} B`;
  if (n < 1024 * 1000) return `${(n / 1024).toFixed(n < 10240 ? 1 : 0)} KB`;
  if (n < 1024 * 1024 * 1000) return `${(n / 1048576).toFixed(n < 10485760 ? 1 : 0)} MB`;
  return `${(n / 1073741824).toFixed(2)} GB`;
}

export function duration(ms: number): string {
  if (ms < 0) return "";
  if (ms < 1) return "<1 ms";
  if (ms < 1000) return `${Math.round(ms)} ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(ms < 10_000 ? 2 : 1)} s`;
  return `${Math.floor(ms / 60_000)}m ${Math.round((ms % 60_000) / 1000)}s`;
}

const clock = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false });

export function time(ts: number): string {
  return `${clock.format(ts)}.${String(Math.floor(ts % 1000)).padStart(3, "0")}`;
}

export type Kind = "json" | "doc" | "js" | "css" | "img" | "font" | "media" | "ws" | "other";

export function kindOf(s: Summary): Kind {
  if (s.flags & FLAG.websocket) return "ws";
  const m = s.mime;
  if (!m) return "other";
  if (m.includes("json") || m.includes("graphql")) return "json";
  if (m === "text/html" || m.includes("xhtml")) return "doc";
  if (m.includes("javascript") || m.includes("ecmascript")) return "js";
  if (m === "text/css") return "css";
  if (m.startsWith("image/")) return "img";
  if (m.includes("font")) return "font";
  if (m.startsWith("video/") || m.startsWith("audio/") || m.includes("mpegurl")) return "media";
  return "other";
}

export function kindLabel(k: Kind): string {
  switch (k) {
    case "json":
      return "JSON";
    case "doc":
      return "HTML";
    case "js":
      return "JS";
    case "css":
      return "CSS";
    case "img":
      return t("kind.image");
    case "font":
      return t("kind.font");
    case "media":
      return t("kind.media");
    case "ws":
      return "WS";
    case "other":
      return "";
  }
}

/** Short type for the table: the kind label, or the subtype for everything else. */
export function typeLabel(s: Summary): string {
  const k = kindOf(s);
  if (k !== "other") return kindLabel(k);
  if (s.flags & FLAG.tunnel) return t("kind.tunnel");
  const sub = s.mime.split("/")[1] ?? "";
  return sub.replace(/^x-/, "").replace(/^vnd\./, "").slice(0, 14);
}

export function statusTone(s: Summary): "ok" | "redirect" | "warn" | "error" | "idle" | "info" {
  if (s.state === "failed") return "error";
  if (s.status === 0) return "idle";
  if (s.status >= 500) return "error";
  if (s.status >= 400) return "warn";
  if (s.status >= 300) return "redirect";
  if (s.status >= 200) return "ok";
  return "info";
}

export const statusText: Record<number, string> = {
  101: "Switching Protocols", 200: "OK", 201: "Created", 202: "Accepted", 204: "No Content", 206: "Partial Content",
  301: "Moved Permanently", 302: "Found", 303: "See Other", 304: "Not Modified", 307: "Temporary Redirect",
  308: "Permanent Redirect", 400: "Bad Request", 401: "Unauthorized", 403: "Forbidden", 404: "Not Found",
  405: "Method Not Allowed", 408: "Request Timeout", 409: "Conflict", 410: "Gone", 413: "Payload Too Large",
  418: "I'm a teapot", 422: "Unprocessable Content", 429: "Too Many Requests", 500: "Internal Server Error",
  502: "Bad Gateway", 503: "Service Unavailable", 504: "Gateway Timeout",
};

export function b64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export async function copy(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const el = document.createElement("textarea");
    el.value = text;
    el.style.position = "fixed";
    el.style.opacity = "0";
    document.body.appendChild(el);
    el.select();
    document.execCommand("copy");
    el.remove();
  }
}
