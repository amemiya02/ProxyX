// Translations. English is the source; the interface language follows the
// system unless the user picks one in Settings.

import { Fragment, type ReactNode } from "react";
import { create } from "zustand";
import { en, type Key } from "../locales/en";
import { zhCN } from "../locales/zh-CN";

export type Locale = "en" | "zh-CN";
export type LocalePref = "system" | Locale;
export type { Key };

type Vars = Record<string, string | number>;
/** `"status.sessions"` for the pair `status.sessions.one` / `.other`. */
type PluralKey = Key extends infer K ? (K extends `${infer Base}.other` ? Base : never) : never;

const tables: Record<Locale, Record<Key, string>> = { en, "zh-CN": zhCN };

export const localeNames: Record<Locale, string> = { en: "English", "zh-CN": "简体中文" };

function detect(): Locale {
  for (const tag of navigator.languages?.length ? navigator.languages : [navigator.language]) {
    const lower = tag.toLowerCase();
    if (lower.startsWith("zh")) return "zh-CN";
    if (lower.startsWith("en")) return "en";
  }
  return "en";
}

function resolve(pref: LocalePref): Locale {
  return pref === "system" ? detect() : pref;
}

function savedPref(): LocalePref {
  const v = localStorage.getItem("proxyx.locale");
  return v === "en" || v === "zh-CN" ? v : "system";
}

interface I18n {
  pref: LocalePref;
  locale: Locale;
  setPref: (pref: LocalePref) => void;
}

export const useI18n = create<I18n>((set) => ({
  pref: savedPref(),
  locale: resolve(savedPref()),
  setPref: (pref) => {
    if (pref === "system") localStorage.removeItem("proxyx.locale");
    else localStorage.setItem("proxyx.locale", pref);
    set({ pref, locale: resolve(pref) });
  },
}));

document.documentElement.lang = useI18n.getState().locale;
useI18n.subscribe((s) => {
  document.documentElement.lang = s.locale;
});
window.addEventListener("languagechange", () => {
  const { pref } = useI18n.getState();
  if (pref === "system") useI18n.setState({ locale: detect() });
});

const isMac = /Mac|iPhone|iPad/.test(navigator.platform);
/** Shortcut modifier as it is written on this platform's keyboard. */
export const mod = isMac ? "⌘" : "Ctrl+";

function fill(template: string, vars?: Vars): string {
  return vars ? template.replace(/\{(\w+)\}/g, (m, k: string) => (k in vars ? String(vars[k]) : m)) : template;
}

export function t(key: Key, vars?: Vars): string {
  return fill(tables[useI18n.getState().locale][key] ?? en[key], vars);
}

/** A counted phrase; `{n}` is the count, formatted for the locale. */
export function plural(key: PluralKey, n: number, vars?: Vars): string {
  const locale = useI18n.getState().locale;
  const form = new Intl.PluralRules(locale).select(n) === "one" ? "one" : "other";
  return t(`${key}.${form}` as Key, { ...vars, n: num(n) });
}

export function num(n: number): string {
  return n.toLocaleString(useI18n.getState().locale);
}

/** Like `t`, with elements in place of some values. */
export function rich(key: Key, parts: Record<string, ReactNode>): ReactNode {
  return t(key)
    .split(/(\{\w+\})/)
    .map((piece, i) => {
      const name = /^\{(\w+)\}$/.exec(piece)?.[1];
      return <Fragment key={i}>{name !== undefined && name in parts ? parts[name] : piece}</Fragment>;
    });
}

/** Subscribes the component to language changes and returns `t`. */
export function useT(): typeof t {
  useI18n((s) => s.locale);
  return t;
}

/** Messages the desktop shell sends as `@code|arg|…`, in the user's language. */
export function localizeError(e: unknown): string {
  const text = typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
  if (!text.startsWith("@")) return text;
  const [code, ...args] = text.slice(1).split("|");
  switch (code) {
    case "sessionGone":
      return t("error.sessionGone");
    case "notListening":
      return t("error.notListening");
    case "rawBytes":
      return t("error.rawBytes", { reason: args.join("|") });
    case "rawBytesCut":
      return t("error.rawBytesCut", { reason: args.join("|") });
    case "rulePattern":
      return t("error.rulePattern", { name: args[0] ?? "", reason: args.slice(1).join("|") });
    default:
      return text;
  }
}
