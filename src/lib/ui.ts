import { create } from "zustand";
import { api } from "./api";
import { localizeError } from "./i18n";
import type { Status } from "./types";

export type Theme = "system" | "light" | "dark";
export type Dialog = null | "rules" | "settings" | "compose" | "update";

export interface ComposeDraft {
  method: string;
  url: string;
  headers: string;
  body: string;
}

interface Ui {
  selected: number | null;
  select: (id: number | null) => void;
  dialog: Dialog;
  open: (d: Dialog) => void;
  draft: ComposeDraft | null;
  compose: (draft: ComposeDraft | null) => void;
  theme: Theme;
  setTheme: (t: Theme) => void;
  status: Status | null;
  refreshStatus: () => Promise<void>;
  toast: { text: string; tone: "ok" | "error" } | null;
  notify: (text: string, tone?: "ok" | "error") => void;
}

let toastTimer = 0;

export const useUi = create<Ui>((set) => ({
  selected: null,
  select: (id) => set({ selected: id }),
  dialog: null,
  open: (dialog) => set({ dialog }),
  draft: null,
  compose: (draft) => set({ draft, dialog: "compose" }),
  theme: (localStorage.getItem("proxyx.theme") as Theme) || "system",
  setTheme: (theme) => {
    localStorage.setItem("proxyx.theme", theme);
    applyTheme(theme);
    set({ theme });
  },
  status: null,
  refreshStatus: async () => {
    try {
      set({ status: await api.status() });
    } catch {
      /* the next poll will try again */
    }
  },
  toast: null,
  notify: (text, tone = "ok") => {
    clearTimeout(toastTimer);
    set({ toast: { text, tone } });
    toastTimer = window.setTimeout(() => set({ toast: null }), tone === "error" ? 6000 : 2200);
  },
}));

export function applyTheme(theme: Theme) {
  const dark = theme === "dark" || (theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}

matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => applyTheme(useUi.getState().theme));

/** Run an action, surfacing a failure as a toast instead of losing it. */
export async function attempt<T>(action: () => Promise<T>, done?: string | ((v: T) => string | null)): Promise<T | undefined> {
  try {
    const v = await action();
    const msg = typeof done === "function" ? done(v) : done;
    if (msg) useUi.getState().notify(msg);
    return v;
  } catch (e) {
    useUi.getState().notify(localizeError(e), "error");
    return undefined;
  }
}
