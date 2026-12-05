export type State = "pending" | "receiving" | "complete" | "failed";

export const FLAG = {
  tls: 1,
  rule: 2,
  mocked: 4,
  replay: 8,
  websocket: 16,
  blocked: 32,
  tunnel: 64,
} as const;

export interface Summary {
  id: number;
  ts: number;
  method: string;
  scheme: string;
  host: string;
  path: string;
  status: number;
  mime: string;
  reqSize: number;
  resSize: number;
  duration: number;
  state: State;
  proto: string;
  flags: number;
  msgs: number;
  error?: string;
}

export interface Timing {
  dns: number | null;
  connect: number | null;
  tls: number | null;
  wait: number | null;
  receive: number | null;
}

export type Headers = [string, string][];

export interface Detail extends Summary {
  url: string;
  reqHeaders: Headers;
  resHeaders: Headers;
  reqVersion: string;
  resVersion: string;
  clientAddr: string;
  remoteAddr: string | null;
  timing: Timing;
  tls: { version: string; cipher: string; alpn: string } | null;
  rule: string | null;
  reqTruncated: boolean;
  resTruncated: boolean;
}

export interface BodyView {
  kind: "empty" | "text" | "image" | "binary";
  mime: string;
  text?: string;
  base64?: string;
  size: number;
  decodedSize: number;
  truncated: boolean;
  clipped: boolean;
  encoding: string;
  note?: string;
}

export interface WsMessage {
  t: number;
  out: boolean;
  kind: "text" | "binary" | "ping" | "pong" | "close";
  size: number;
  data: string;
  truncated: boolean;
}

export interface Batch {
  upserts: Summary[];
  removed: number[];
  cleared: boolean;
}

export interface Status {
  listening: boolean;
  port: number;
  lanIp: string | null;
  recording: boolean;
  systemProxy: boolean;
  certTrusted: boolean;
  certPath: string;
  error: string | null;
}

export interface Settings {
  port: number;
  allowLan: boolean;
  decrypt: boolean;
  bypass: string[];
  insecureUpstream: boolean;
  bodyCap: number;
  maxSessions: number;
}

export interface HeaderPair {
  name: string;
  value: string;
}

export type Action =
  | { type: "block" }
  | { type: "mapRemote"; target: string }
  | { type: "mapLocal"; status: number; headers: HeaderPair[]; body: string }
  | { type: "rewrite"; reqSet: HeaderPair[]; reqRemove: string[]; resSet: HeaderPair[]; resRemove: string[] }
  | { type: "delay"; ms: number };

export interface Rule {
  id: string;
  name: string;
  enabled: boolean;
  pattern: string;
  method: string;
  action: Action;
}

export interface SendSpec {
  method: string;
  url: string;
  headers: Headers;
  body: string;
}
