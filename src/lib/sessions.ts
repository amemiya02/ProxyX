// The session list lives outside React: updates arrive in bursts of
// thousands, and only the rows on screen should ever re-render.

import { useSyncExternalStore } from "react";
import { api } from "./api";
import { kindOf, type Kind } from "./format";
import { type Batch, type Summary } from "./types";

export type KindFilter = "all" | Kind | "error";

export interface Filter {
  text: string;
  kind: KindFilter;
  host: string | null;
}

type Predicate = (s: Summary) => boolean;

/**
 * Filter syntax: words must all appear in the URL; `-word` excludes;
 * `status:404`, `status:5xx`, `method:post`, `host:api`, `type:json` narrow
 * by field.
 */
function compile(f: Filter): Predicate {
  const tests: Predicate[] = [];
  if (f.host) {
    const h = f.host;
    tests.push((s) => s.host === h);
  }
  if (f.kind === "error") tests.push((s) => s.state === "failed" || s.status >= 400);
  else if (f.kind !== "all") {
    const k = f.kind;
    tests.push((s) => kindOf(s) === k);
  }
  for (const raw of f.text.toLowerCase().split(/\s+/).filter(Boolean)) {
    const negate = raw.startsWith("-") && raw.length > 1;
    const term = negate ? raw.slice(1) : raw;
    const [key, value] = term.includes(":") ? [term.slice(0, term.indexOf(":")), term.slice(term.indexOf(":") + 1)] : ["", term];
    let test: Predicate;
    if (key === "status" && value) {
      const m = /^(\d)xx$/.exec(value);
      test = m ? (s) => Math.floor(s.status / 100) === Number(m[1]) : (s) => String(s.status).startsWith(value);
    } else if (key === "method" && value) test = (s) => s.method.toLowerCase() === value;
    else if (key === "host" && value) test = (s) => s.host.toLowerCase().includes(value);
    else if (key === "type" && value) test = (s) => s.mime.includes(value) || kindOf(s) === value;
    else test = (s) => haystack(s).includes(term);
    tests.push(negate ? (s) => !test(s) : test);
  }
  return (s) => {
    for (const t of tests) if (!t(s)) return false;
    return true;
  };
}

const keys = new WeakMap<Summary, string>();
function haystack(s: Summary): string {
  let k = keys.get(s);
  if (k === undefined) {
    k = `${s.host}${s.path}`.toLowerCase();
    keys.set(s, k);
  }
  return k;
}

class SessionStore {
  rows = new Map<number, Summary>();
  /** Every session id, oldest first. */
  all: number[] = [];
  /** Ids passing the current filter, oldest first. */
  view: number[] = [];
  hosts = new Map<string, number>();
  filter: Filter = { text: "", kind: "all", host: null };
  /** Arrival timestamps of recent requests, for the activity meter. */
  recent: number[] = [];
  totalBytes = 0;

  private match: Predicate = () => true;
  private version = 0;
  private listeners = new Set<() => void>();
  private scheduled = false;

  subscribe = (fn: () => void) => {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  };
  snapshot = () => this.version;

  private notify() {
    if (this.scheduled) return;
    this.scheduled = true;
    requestAnimationFrame(() => {
      this.scheduled = false;
      this.version++;
      for (const fn of this.listeners) fn();
    });
  }

  private rebuild() {
    const out: number[] = [];
    for (const id of this.all) {
      const s = this.rows.get(id);
      if (s && this.match(s)) out.push(id);
    }
    this.view = out;
  }

  setFilter(patch: Partial<Filter>) {
    this.filter = { ...this.filter, ...patch };
    this.match = compile(this.filter);
    this.rebuild();
    this.notify();
  }

  apply(b: Batch) {
    let dirty = false;
    if (b.cleared) {
      this.rows.clear();
      this.all = [];
      this.view = [];
      this.hosts.clear();
      this.totalBytes = 0;
      this.recent = [];
    }
    if (b.removed.length) {
      for (const id of b.removed) {
        const s = this.rows.get(id);
        if (!s) continue;
        this.rows.delete(id);
        const n = (this.hosts.get(s.host) ?? 1) - 1;
        if (n > 0) this.hosts.set(s.host, n);
        else this.hosts.delete(s.host);
      }
      this.all = this.all.filter((id) => this.rows.has(id));
      dirty = true;
    }
    const now = Date.now();
    for (const s of b.upserts) {
      const old = this.rows.get(s.id);
      this.rows.set(s.id, s);
      if (!old) {
        this.all.push(s.id);
        this.hosts.set(s.host, (this.hosts.get(s.host) ?? 0) + 1);
        this.totalBytes += s.reqSize + s.resSize;
        if (now - s.ts < 30_000) this.recent.push(s.ts);
        if (!dirty && this.match(s)) this.view.push(s.id);
      } else {
        this.totalBytes += s.reqSize + s.resSize - old.reqSize - old.resSize;
        // A status or type arriving later can move a row in or out of view.
        if (!dirty && this.match(old) !== this.match(s)) dirty = true;
      }
    }
    if (this.recent.length > 4000) this.recent = this.recent.slice(-2000);
    if (dirty) this.rebuild();
    this.notify();
  }
}

export const sessions = new SessionStore();

let started = false;
export function startSessions() {
  if (started) return;
  started = true;
  void api.subscribe((b) => sessions.apply(b));
}

/** Re-render whenever the session list changes (at most once per frame). */
export function useSessionsVersion(): number {
  return useSyncExternalStore(sessions.subscribe, sessions.snapshot);
}

/** One row, re-rendering only when that row's summary object is replaced. */
export function useSession(id: number | null): Summary | undefined {
  return useSyncExternalStore(sessions.subscribe, () => (id === null ? undefined : sessions.rows.get(id)));
}
