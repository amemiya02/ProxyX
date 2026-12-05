// Checks GitHub for a newer signed release and installs it on request.

import { create } from "zustand";
import { api, inTauri } from "./api";
import { localizeError, t } from "./i18n";
import { useUi } from "./ui";

type Phase = "idle" | "checking" | "available" | "downloading" | "installing" | "restarting" | "error";

interface Pending {
  version: string;
  body?: string;
  download(onEvent: (e: DownloadEvent) => void): Promise<void>;
  install(): Promise<void>;
}

type DownloadEvent =
  | { event: "Started"; data: { contentLength?: number } }
  | { event: "Progress"; data: { chunkLength: number } }
  | { event: "Finished" };

interface Updater {
  /** Version of the running app. */
  current: string;
  phase: Phase;
  /** The newer version, once one has been found. */
  version: string | null;
  notes: string;
  done: number;
  total: number | null;
  error: string | null;
  /** Result of the last check the user asked for. */
  upToDate: boolean;
  auto: boolean;
  setAuto: (on: boolean) => void;
  check: (manual?: boolean) => Promise<void>;
  install: () => Promise<void>;
}

const CHECK_EVERY = 6 * 60 * 60 * 1000;
const RESTORE_PROXY = "proxyx.restoreSystemProxy";
let pending: Pending | null = null;
let downloaded = false;

async function lookUp(): Promise<Pending | null> {
  if (inTauri) {
    const { check } = await import("@tauri-apps/plugin-updater");
    return await check();
  }
  // In a plain browser, `?update` shows the flow against a pretend release.
  if (!new URLSearchParams(location.search).has("update")) return null;
  return {
    version: "0.2.0",
    body: "- Breakpoints: pause a request, edit it, and let it continue\n- Network throttling profiles\n- Faster body search in large captures",
    async download(onEvent) {
      const total = 9_400_000;
      onEvent({ event: "Started", data: { contentLength: total } });
      for (let i = 0; i < 40; i++) {
        await new Promise((r) => setTimeout(r, 60));
        onEvent({ event: "Progress", data: { chunkLength: total / 40 } });
      }
      onEvent({ event: "Finished" });
    },
    install: () => new Promise((r) => setTimeout(r, 600)),
  };
}

export const useUpdater = create<Updater>((set, get) => ({
  current: "",
  phase: "idle",
  version: null,
  notes: "",
  done: 0,
  total: null,
  error: null,
  upToDate: false,
  auto: localStorage.getItem("proxyx.autoUpdate") !== "off",
  setAuto: (auto) => {
    localStorage.setItem("proxyx.autoUpdate", auto ? "on" : "off");
    set({ auto });
  },

  check: async (manual = false) => {
    const { phase } = get();
    // A check must not disturb a download or an install in progress.
    if (phase !== "idle" && phase !== "available" && phase !== "error") return;
    if (phase !== "idle" && !manual) return;
    set({ phase: "checking", upToDate: false, error: null });
    try {
      const found = await lookUp();
      if (found) {
        if (found.version !== pending?.version) downloaded = false;
        pending = found;
        set({ phase: "available", version: found.version, notes: found.body?.trim() ?? "" });
      } else {
        pending = null;
        set({ phase: "idle", version: null, upToDate: manual });
      }
    } catch (e) {
      // A background check that fails (offline, rate limit) stays quiet.
      set({ phase: pending ? "available" : "idle" });
      if (manual) useUi.getState().notify(t("update.checkFailed", { reason: localizeError(e) }), "error");
    }
  },

  install: async () => {
    const update = pending;
    if (!update) return;
    try {
      if (!downloaded) {
        set({ phase: "downloading", done: 0, total: null, error: null });
        await update.download((e) => {
          if (e.event === "Started") set({ total: e.data.contentLength ?? null });
          else if (e.event === "Progress") set((s) => ({ done: s.done + e.data.chunkLength }));
        });
        downloaded = true;
      }
      set({ phase: "installing", error: null });
      // The system proxy must not point at ProxyX while it is being replaced.
      // Remember that it was on, so the new version can switch it back.
      const proxied = useUi.getState().status?.systemProxy === true;
      if (proxied) localStorage.setItem(RESTORE_PROXY, "1");
      await api.prepareExit();
      try {
        await update.install();
      } catch (e) {
        if (proxied) {
          localStorage.removeItem(RESTORE_PROXY);
          await api.setSystemProxy(true).catch(() => {});
          void useUi.getState().refreshStatus();
        }
        throw e;
      }
      set({ phase: "restarting" });
      await api.restart();
    } catch (e) {
      set({ phase: "error", error: localizeError(e) });
    }
  },
}));

let started = false;
export function startUpdater() {
  if (started) return;
  started = true;
  void api.version().then((current) => useUpdater.setState({ current }));
  // First launch after an update: put the system proxy back as it was.
  if (localStorage.getItem(RESTORE_PROXY)) {
    localStorage.removeItem(RESTORE_PROXY);
    void api
      .setSystemProxy(true)
      .catch(() => {})
      .then(() => useUi.getState().refreshStatus());
  }
  const tick = () => {
    if (useUpdater.getState().auto) void useUpdater.getState().check();
  };
  setTimeout(tick, 4000);
  setInterval(tick, CHECK_EVERY);
}
