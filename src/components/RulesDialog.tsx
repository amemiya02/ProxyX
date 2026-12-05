import { Plus, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { t as translate, useT, type Key } from "../lib/i18n";
import type { Action, HeaderPair, Rule } from "../lib/types";
import { attempt, useUi } from "../lib/ui";
import { Button, cx, Field, IconButton, Modal, Switch } from "./ui";

const kinds: { type: Action["type"]; label: Key; about: Key; make: () => Action }[] = [
  { type: "mapLocal", label: "rules.mock", about: "rules.mockAbout", make: () => ({ type: "mapLocal", status: 200, headers: [], body: "" }) },
  { type: "mapRemote", label: "rules.redirect", about: "rules.redirectAbout", make: () => ({ type: "mapRemote", target: "" }) },
  { type: "rewrite", label: "rules.rewrite", about: "rules.rewriteAbout", make: () => ({ type: "rewrite", reqSet: [], reqRemove: [], resSet: [], resRemove: [] }) },
  { type: "delay", label: "rules.delay", about: "rules.delayAbout", make: () => ({ type: "delay", ms: 1000 }) },
  { type: "block", label: "rules.block", about: "rules.blockAbout", make: () => ({ type: "block" }) },
];

const pairsToText = (p: HeaderPair[]) => p.map((h) => `${h.name}: ${h.value}`).join("\n");
const textToPairs = (t: string): HeaderPair[] =>
  t.split("\n").map((l) => l.trim()).filter((l) => l.includes(":")).map((l) => ({ name: l.slice(0, l.indexOf(":")).trim(), value: l.slice(l.indexOf(":") + 1).trim() }));
const listToText = (l: string[]) => l.join("\n");
const textToList = (t: string) => t.split("\n").map((l) => l.trim()).filter(Boolean);

export function RulesDialog() {
  const t = useT();
  const open = useUi((s) => s.open);
  const [rules, setRules] = useState<Rule[] | null>(null);
  const [current, setCurrent] = useState<string | null>(null);
  useEffect(() => {
    void api.getRules().then((r) => {
      setRules(r);
      setCurrent(r[0]?.id ?? null);
    });
  }, []);
  if (!rules) return null;

  const rule = rules.find((r) => r.id === current) ?? null;
  const patch = (p: Partial<Rule>) => setRules(rules.map((r) => (r.id === current ? { ...r, ...p } : r)));
  const add = () => {
    const id = crypto.randomUUID();
    setRules([...rules, { id, name: translate("rules.newName"), enabled: true, pattern: "", method: "", action: kinds[0].make() }]);
    setCurrent(id);
  };
  const save = async () => {
    const ok = await attempt(async () => {
      await api.setRules(rules);
      return true;
    }, t("toast.rulesSaved"));
    if (ok) open(null);
  };

  return (
    <Modal
      title={t("rules.title")}
      width={860}
      onClose={() => open(null)}
      footer={
        <>
          <Button variant="ghost" onClick={() => open(null)}>
            {t("common.cancel")}
          </Button>
          <Button variant="primary" onClick={save}>
            {t("rules.save")}
          </Button>
        </>
      }
    >
      <div className="flex h-[520px]">
        <div className="flex w-[250px] shrink-0 flex-col border-r border-line bg-bg">
          <div className="min-h-0 flex-1 overflow-auto p-1.5">
            {rules.map((r) => (
              <div
                key={r.id}
                role="button"
                tabIndex={0}
                onClick={() => setCurrent(r.id)}
                onKeyDown={(e) => e.key === "Enter" && setCurrent(r.id)}
                className={cx("flex items-center gap-2.5 rounded-md px-2.5 py-2", r.id === current ? "bg-accent-soft" : "hover:bg-hover")}
              >
                <Switch checked={r.enabled} onChange={(v) => setRules(rules.map((x) => (x.id === r.id ? { ...x, enabled: v } : x)))} label={t("rules.enable", { name: r.name })} />
                <div className="min-w-0 flex-1">
                  <p className={cx("truncate text-[12.5px] font-medium", !r.enabled && "text-dim")}>{r.name || t("rules.untitled")}</p>
                  <p className="truncate text-[11.5px] text-faint">{t(kinds.find((k) => k.type === r.action.type)!.label)}</p>
                </div>
              </div>
            ))}
            {rules.length === 0 && <p className="p-3 text-[12.5px] leading-snug text-dim">{t("rules.intro")}</p>}
          </div>
          <div className="border-t border-line p-2">
            <Button className="w-full" onClick={add}>
              <Plus size={14} /> {t("rules.add")}
            </Button>
          </div>
        </div>

        {rule ? (
          <div className="min-w-0 flex-1 space-y-4 overflow-auto p-5">
            <div className="flex items-end gap-2">
              <div className="flex-1">
                <Field label={t("rules.name")}>
                  <input className="field" value={rule.name} onChange={(e) => patch({ name: e.target.value })} />
                </Field>
              </div>
              <IconButton
                label={t("rules.delete")}
                className="mb-px hover:!text-error"
                onClick={() => {
                  const rest = rules.filter((r) => r.id !== rule.id);
                  setRules(rest);
                  setCurrent(rest[0]?.id ?? null);
                }}
              >
                <Trash2 size={15} />
              </IconButton>
            </div>
            <div className="grid grid-cols-[1fr_120px] gap-3">
              <Field label={t("rules.pattern")} hint={t("rules.patternHint")}>
                <input className="field font-mono !text-[12px]" spellCheck={false} placeholder="*.example.com/api/*" value={rule.pattern} onChange={(e) => patch({ pattern: e.target.value })} />
              </Field>
              <Field label={t("rules.method")}>
                <select className="field" value={rule.method} onChange={(e) => patch({ method: e.target.value })}>
                  <option value="">{t("common.any")}</option>
                  {["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"].map((m) => (
                    <option key={m}>{m}</option>
                  ))}
                </select>
              </Field>
            </div>
            <Field label={t("rules.then")} hint={t(kinds.find((k) => k.type === rule.action.type)!.about)}>
              <select className="field" value={rule.action.type} onChange={(e) => patch({ action: kinds.find((k) => k.type === e.target.value)!.make() })}>
                {kinds.map((k) => (
                  <option key={k.type} value={k.type}>
                    {t(k.label)}
                  </option>
                ))}
              </select>
            </Field>
            <ActionEditor action={rule.action} onChange={(action) => patch({ action })} />
          </div>
        ) : (
          <div className="grid flex-1 place-items-center p-8 text-center text-dim">
            <div>
              <p className="text-[14px] font-medium text-fg">{t("rules.noneTitle")}</p>
              <p className="mt-1">{t("rules.noneText")}</p>
            </div>
          </div>
        )}
      </div>
    </Modal>
  );
}

function ActionEditor({ action, onChange }: { action: Action; onChange: (a: Action) => void }) {
  const t = useT();
  switch (action.type) {
    case "block":
      return null;
    case "delay":
      return (
        <Field label={t("rules.delayMs")}>
          <input type="number" min={0} step={100} className="field num w-40" value={action.ms} onChange={(e) => onChange({ ...action, ms: Math.max(0, Number(e.target.value)) })} />
        </Field>
      );
    case "mapRemote":
      return (
        <Field label={t("rules.sendTo")} hint={t("rules.sendToHint")}>
          <input className="field font-mono !text-[12px]" spellCheck={false} placeholder="http://localhost:3000" value={action.target} onChange={(e) => onChange({ ...action, target: e.target.value })} />
        </Field>
      );
    case "mapLocal":
      return (
        <>
          <Field label={t("rules.statusCode")}>
            <input type="number" min={100} max={599} className="field num w-28" value={action.status} onChange={(e) => onChange({ ...action, status: Number(e.target.value) })} />
          </Field>
          <Field label={t("rules.resHeaders")} hint={t("rules.resHeadersHint")}>
            <textarea rows={2} className="field font-mono !text-[12px]" spellCheck={false} placeholder="cache-control: no-store" defaultValue={pairsToText(action.headers)} onBlur={(e) => onChange({ ...action, headers: textToPairs(e.target.value) })} />
          </Field>
          <Field label={t("rules.resBody")}>
            <textarea rows={8} className="field font-mono !text-[12px]" spellCheck={false} placeholder='{"ok": true}' value={action.body} onChange={(e) => onChange({ ...action, body: e.target.value })} />
          </Field>
        </>
      );
    case "rewrite":
      return (
        <div className="grid grid-cols-2 gap-3">
          <Field label={t("rules.reqSet")} hint={t("rules.reqSetHint")}>
            <textarea rows={3} className="field font-mono !text-[12px]" spellCheck={false} defaultValue={pairsToText(action.reqSet)} onBlur={(e) => onChange({ ...action, reqSet: textToPairs(e.target.value) })} />
          </Field>
          <Field label={t("rules.reqRemove")} hint={t("rules.reqRemoveHint")}>
            <textarea rows={3} className="field font-mono !text-[12px]" spellCheck={false} defaultValue={listToText(action.reqRemove)} onBlur={(e) => onChange({ ...action, reqRemove: textToList(e.target.value) })} />
          </Field>
          <Field label={t("rules.resSet")}>
            <textarea rows={3} className="field font-mono !text-[12px]" spellCheck={false} placeholder="access-control-allow-origin: *" defaultValue={pairsToText(action.resSet)} onBlur={(e) => onChange({ ...action, resSet: textToPairs(e.target.value) })} />
          </Field>
          <Field label={t("rules.resRemove")}>
            <textarea rows={3} className="field font-mono !text-[12px]" spellCheck={false} placeholder="content-security-policy" defaultValue={listToText(action.resRemove)} onBlur={(e) => onChange({ ...action, resRemove: textToList(e.target.value) })} />
          </Field>
        </div>
      );
  }
}
