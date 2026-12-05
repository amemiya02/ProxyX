// Simulated backend for working on the interface in a plain browser.

import type { Api } from "./api";
import { FLAG, type Batch, type BodyView, type Detail, type Rule, type Settings, type Summary, type WsMessage } from "./types";

const samples: [string, string, string, string, number][] = [
  ["GET", "api.github.com", "/repos/tauri-apps/tauri/issues?state=open&per_page=30", "application/json", 14200],
  ["GET", "api.github.com", "/user/notifications?all=false", "application/json", 2100],
  ["GET", "www.figma.com", "/api/files/recent", "application/json", 3900],
  ["GET", "www.figma.com", "/", "text/html", 18900],
  ["POST", "api.stripe.com", "/v1/payment_intents", "application/json", 1840],
  ["GET", "api.stripe.com", "/v1/customers/cus_Qx81?expand[]=subscriptions", "application/json", 5200],
  ["GET", "cdn.jsdelivr.net", "/npm/react@19.3.1/umd/react.production.min.js", "application/javascript", 48100],
  ["GET", "cdn.jsdelivr.net", "/npm/@fontsource/geist@5.3.0/index.css", "text/css", 22700],
  ["GET", "fonts.gstatic.com", "/s/geist/v3/gyByhwUxId8gMEwcGFU.woff2", "font/woff2", 31200],
  ["GET", "images.unsplash.com", "/photo-1707343843437-caacff5cfa74?w=1200&q=80", "image/jpeg", 284000],
  ["POST", "api.linear.app", "/graphql", "application/json", 6120],
  ["PUT", "api.linear.app", "/v2/workspaces/8841/settings", "application/json", 310],
  ["DELETE", "api.linear.app", "/v2/sessions/current", "", 0],
  ["PATCH", "api.github.com", "/user", "application/json", 720],
  ["GET", "api.openweathermap.org", "/data/2.5/forecast?lat=31.23&lon=121.47&units=metric", "application/json", 15800],
  ["POST", "edge.vercel-insights.com", "/v1/vitals", "text/plain", 2],
  ["GET", "registry.npmjs.org", "/react/-/react-19.3.1.tgz", "application/octet-stream", 912000],
  ["GET", "registry.npmjs.org", "/@tauri-apps%2fapi", "application/json", 41800],
];

const jsonBody = JSON.stringify({
  id: "pi_3QxK2mLkdIwHu7ix1a2b3c4d",
  object: "payment_intent",
  amount: 4200,
  currency: "usd",
  status: "requires_payment_method",
  livemode: false,
  created: 1764921600,
  metadata: { order_id: "ord_8841", plan: "team", seats: 12 },
  payment_method_types: ["card", "link"],
  next_action: null,
  charges: { object: "list", data: [], has_more: false, total_count: 0, url: "/v1/charges?payment_intent=pi_3QxK2m" },
  description: "ProxyX is a network debugging proxy — this response is simulated.",
});

export function mockApi(): Api {
  const rows = new Map<number, Summary>();
  let nextId = 1;
  let emit: (b: Batch) => void = () => {};
  let recording = true;
  let systemProxy = false;
  let certTrusted = false;
  let rules: Rule[] = [
    { id: "r1", name: "Mock feature flags", enabled: true, pattern: "*/api/flags*", method: "", action: { type: "mapLocal", status: 200, headers: [], body: '{"newCheckout": true}' } },
    { id: "r2", name: "Staging API to localhost", enabled: true, pattern: "https://staging.example.com/*", method: "", action: { type: "mapRemote", target: "http://localhost:3000" } },
    { id: "r3", name: "Block analytics", enabled: false, pattern: "*google-analytics.com*", method: "", action: { type: "block" } },
  ];
  let settings: Settings = { port: 9090, allowLan: false, decrypt: true, bypass: ["*.apple.com"], insecureUpstream: false, bodyCap: 16777216, maxSessions: 50000 };

  const pick = <T,>(a: T[]) => a[Math.floor(Math.random() * a.length)];

  function spawn(ts = Date.now(), finished = false) {
    const [method, host, path, mime, size] = pick(samples);
    const roll = Math.random();
    const status = roll < 0.8 ? 200 : roll < 0.86 ? 304 : roll < 0.9 ? 201 : roll < 0.94 ? 404 : roll < 0.97 ? 401 : 500;
    const total = 20 + Math.random() ** 3 * 2400;
    const s: Summary = {
      id: nextId++, ts, method, scheme: "https", host, path, status: 0, mime: "", reqSize: method === "GET" ? 0 : 180 + Math.floor(Math.random() * 900),
      resSize: 0, duration: -1, state: "pending", proto: "", flags: FLAG.tls | (Math.random() < 0.06 ? FLAG.rule : 0), msgs: 0,
    };
    const finish = (): Summary => {
      const failed = roll > 0.985;
      return failed
        ? { ...s, state: "failed", duration: total, error: "could not connect to " + s.host + ":443: Connection refused (os error 61)" }
        : { ...s, status, mime: status === 304 ? "" : mime, resSize: status === 304 ? 0 : Math.round(size * (0.6 + Math.random())), duration: total, state: "complete", proto: Math.random() < 0.8 ? "HTTP/2" : "HTTP/1.1" };
    };
    if (finished) {
      const done = finish();
      rows.set(done.id, done);
      return done;
    }
    rows.set(s.id, s);
    emit({ upserts: [s], removed: [], cleared: false });
    setTimeout(() => {
      if (!rows.has(s.id)) return;
      const done = finish();
      rows.set(done.id, done);
      emit({ upserts: [done], removed: [], cleared: false });
    }, total);
    return s;
  }

  function seed(): Summary[] {
    const out: Summary[] = [];
    let t = Date.now() - 42_000;
    for (let i = 0; i < 260; i++) {
      t += Math.random() ** 2 * 420;
      out.push(spawn(t, true));
    }
    const ws: Summary = { id: nextId++, ts: t + 300, method: "GET", scheme: "https", host: "realtime.supabase.co", path: "/realtime/v1/websocket?vsn=1.0.0", status: 101, mime: "", reqSize: 1840, resSize: 9120, duration: -1, state: "receiving", proto: "WebSocket", flags: FLAG.tls | FLAG.websocket, msgs: 6 };
    rows.set(ws.id, ws);
    out.push(ws);
    return out;
  }

  function loop() {
    if (recording) {
      const n = Math.random() < 0.3 ? 1 + Math.floor(Math.random() * 5) : 0;
      for (let i = 0; i < n; i++) spawn();
    }
    setTimeout(loop, 250 + Math.random() * 900);
  }

  const detail = (id: number): Detail | null => {
    const s = rows.get(id);
    if (!s) return null;
    const ws = (s.flags & FLAG.websocket) !== 0;
    return {
      ...s,
      url: `https://${s.host}${s.path}`,
      reqHeaders: [
        [":authority", s.host], ["accept", "application/json, text/plain, */*"], ["accept-encoding", "gzip, deflate, br, zstd"],
        ["accept-language", "en-US,en;q=0.9,zh-CN;q=0.8"], ["authorization", "Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiI4ODQxIn0.q3J1c3R5"],
        ["cache-control", "no-cache"], ["content-type", "application/json"], ["origin", "https://app.example.com"],
        ["user-agent", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.1 Safari/605.1.15"],
        ["x-request-id", "req_01JE8Z4T0QW3V9"],
      ],
      resHeaders: s.status
        ? [
            ["content-type", s.mime ? `${s.mime}; charset=utf-8` : "text/plain"], ["content-encoding", "br"], ["cache-control", "private, max-age=0, must-revalidate"],
            ["date", new Date(s.ts).toUTCString()], ["etag", 'W/"5f2a-9c1b7e"'], ["server", "cloudflare"], ["strict-transport-security", "max-age=31536000; includeSubDomains"],
            ["x-ratelimit-remaining", "4987"], ["vary", "Accept-Encoding, Origin"],
          ]
        : [],
      reqVersion: "HTTP/2", resVersion: ws ? "HTTP/1.1" : s.proto, clientAddr: "127.0.0.1:61234", remoteAddr: s.status ? "104.18.32.47:443" : null,
      timing: s.status ? { dns: s.id % 4 === 0 ? 11.2 : null, connect: s.id % 4 === 0 ? 23.8 : null, tls: s.id % 4 === 0 ? 41.5 : null, wait: Math.max(4, s.duration * 0.7), receive: s.duration > 0 ? s.duration * 0.3 : null } : { dns: null, connect: null, tls: null, wait: null, receive: null },
      tls: s.status ? { version: "TLS 1.3", cipher: "TLS13_AES_128_GCM_SHA256", alpn: ws ? "http/1.1" : "h2" } : null,
      rule: s.flags & FLAG.rule ? "Mock feature flags" : null, reqTruncated: false, resTruncated: false,
    };
  };

  const body = (id: number, side: "req" | "res"): BodyView => {
    const s = rows.get(id)!;
    const empty: BodyView = { kind: "empty", mime: "", size: 0, decodedSize: 0, truncated: false, clipped: false, encoding: "" };
    if (side === "req") {
      if (s.method === "GET" || s.method === "DELETE") return empty;
      const text = JSON.stringify({ query: "query Viewer { viewer { id name teams { id name } } }", variables: { first: 20 } });
      return { ...empty, kind: "text", mime: "application/json", text, size: text.length, decodedSize: text.length };
    }
    if (!s.resSize) return empty;
    if (s.mime.startsWith("image/")) {
      const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="640" height="400"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#7b8cff"/><stop offset="1" stop-color="#4cc38a"/></linearGradient></defs><rect width="640" height="400" fill="url(#g)"/></svg>`;
      return { ...empty, kind: "image", mime: "image/svg+xml", base64: btoa(svg), size: s.resSize, decodedSize: s.resSize };
    }
    if (s.mime.includes("octet") || s.mime.includes("font")) {
      const raw = Array.from({ length: 600 }, (_, i) => String.fromCharCode((i * 37 + 11) % 256)).join("");
      return { ...empty, kind: "binary", mime: s.mime, base64: btoa(raw), size: s.resSize, decodedSize: s.resSize, clipped: true };
    }
    const text = s.mime.includes("json") ? jsonBody : s.mime.includes("html") ? "<!doctype html>\n<html>\n  <head><title>Example</title></head>\n  <body>\n    <h1>Hello</h1>\n  </body>\n</html>\n" : "body { margin: 0 }\n.app { display: grid; grid-template-columns: 240px 1fr }\n";
    return { ...empty, kind: "text", mime: s.mime, text, size: s.resSize, decodedSize: text.length, encoding: "br" };
  };

  const wsMessages: WsMessage[] = [
    { t: 120, out: true, kind: "text", size: 96, data: '{"topic":"realtime:public:messages","event":"phx_join","payload":{"config":{"broadcast":{"self":false}}},"ref":"1"}', truncated: false },
    { t: 171, out: false, kind: "text", size: 74, data: '{"event":"phx_reply","payload":{"response":{},"status":"ok"},"ref":"1","topic":"realtime:public:messages"}', truncated: false },
    { t: 4170, out: false, kind: "text", size: 180, data: '{"event":"INSERT","payload":{"record":{"id":412,"body":"Deploy finished","author":"ci-bot"},"table":"messages"},"topic":"realtime:public:messages"}', truncated: false },
    { t: 25_000, out: true, kind: "ping", size: 0, data: "", truncated: false },
    { t: 25_031, out: false, kind: "pong", size: 0, data: "", truncated: false },
    { t: 30_120, out: true, kind: "binary", size: 12, data: btoa("\x00\x01\x02\x03\xff\xfe\x10\x20\x30\x40\x50\x60"), truncated: false },
  ];

  const wait = <T,>(v: T) => new Promise<T>((r) => setTimeout(() => r(v), 30));

  return {
    async subscribe(onBatch) {
      emit = onBatch;
      onBatch({ upserts: seed(), removed: [], cleared: true });
      loop();
    },
    status: async () => ({ listening: true, port: settings.port, lanIp: "192.168.1.24", recording, systemProxy, certTrusted, certPath: "~/Library/Application Support/dev.proxyx.app/proxyx-ca.pem", error: null }),
    detail: (id) => wait(detail(id)),
    body: (id, side) => wait(body(id, side)),
    wsMessages: async (_id, from) => wsMessages.slice(from),
    async clear() {
      rows.clear();
      emit({ upserts: [], removed: [], cleared: true });
    },
    async remove(ids) {
      ids.forEach((id) => rows.delete(id));
      emit({ upserts: [], removed: ids, cleared: false });
    },
    async setRecording(on) {
      recording = on;
    },
    getSettings: async () => settings,
    async setSettings(s) {
      settings = s;
    },
    getRules: async () => rules,
    async setRules(r) {
      rules = r;
    },
    async setSystemProxy(on) {
      systemProxy = on;
    },
    async trustCert() {
      certTrusted = true;
    },
    exportCert: async () => true,
    curl: async (id) => `curl 'https://${rows.get(id)?.host}${rows.get(id)?.path}' \\\n  -H 'accept: application/json' \\\n  --compressed`,
    exportHar: async (ids) => ids.length,
    replay: async () => spawn().id,
    send: async () => spawn().id,
    version: async () => "0.1.0",
    async prepareExit() {},
    restart: async () => location.reload(),
  };
}
