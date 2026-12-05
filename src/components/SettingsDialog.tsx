import { ShieldAlert, ShieldCheck } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { localeNames, rich, useI18n, useT, type Locale, type LocalePref } from "../lib/i18n";
import type { Settings } from "../lib/types";
import { attempt, useUi, type Theme } from "../lib/ui";
import { useUpdater } from "../lib/updater";
import { Button, cx, Field, Modal, Switch } from "./ui";

export function SettingsDialog() {
  const t = useT();
  const open = useUi((s) => s.open);
  const theme = useUi((s) => s.theme);
  const setTheme = useUi((s) => s.setTheme);
  const pref = useI18n((s) => s.pref);
  const setPref = useI18n((s) => s.setPref);
  const updater = useUpdater();
  const status = useUi((s) => s.status);
  const refresh = useUi((s) => s.refreshStatus);
  const [settings, setSettings] = useState<Settings | null>(null);
  useEffect(() => {
    void api.getSettings().then(setSettings);
    void refresh();
  }, [refresh]);
  if (!settings) return null;
  const patch = (p: Partial<Settings>) => setSettings({ ...settings, ...p });

  const save = async () => {
    const ok = await attempt(async () => {
      await api.setSettings(settings);
      return true;
    }, t("toast.settingsSaved"));
    await refresh();
    if (ok) open(null);
  };
  const trusted = !!status?.certTrusted;
  const device = status?.lanIp ? `${status.lanIp}:${settings.port}` : null;

  return (
    <Modal
      title={t("settings.title")}
      width={600}
      onClose={() => open(null)}
      footer={
        <>
          <Button variant="ghost" onClick={() => open(null)}>
            {t("common.cancel")}
          </Button>
          <Button variant="primary" onClick={save}>
            {t("settings.save")}
          </Button>
        </>
      }
    >
      <div className="space-y-6 p-5">
        <section>
          <h3 className="mb-2.5 text-[13px] font-semibold">{t("settings.general")}</h3>
          <div className="grid grid-cols-2 gap-3">
            <Field label={t("settings.language")}>
              <select className="field" value={pref} onChange={(e) => setPref(e.target.value as LocalePref)}>
                <option value="system">{t("settings.languageSystem")}</option>
                {(Object.keys(localeNames) as Locale[]).map((l) => (
                  <option key={l} value={l}>
                    {localeNames[l]}
                  </option>
                ))}
              </select>
            </Field>
            <Field label={t("settings.appearance")}>
              <select className="field" value={theme} onChange={(e) => setTheme(e.target.value as Theme)}>
                <option value="system">{t("theme.system")}</option>
                <option value="light">{t("theme.light")}</option>
                <option value="dark">{t("theme.dark")}</option>
              </select>
            </Field>
          </div>
        </section>

        <section>
          <h3 className="mb-2.5 text-[13px] font-semibold">HTTPS</h3>
          <div className={cx("flex items-center gap-3 rounded-lg border p-3.5", trusted ? "border-line bg-bg" : "border-redirect/35 bg-redirect/8")}>
            {trusted ? <ShieldCheck size={22} className="shrink-0 text-ok" /> : <ShieldAlert size={22} className="shrink-0 text-redirect" />}
            <div className="min-w-0 flex-1">
              <p className="font-medium">{trusted ? t("settings.certTrusted") : t("settings.certUntrusted")}</p>
              <p className="mt-0.5 text-[12.5px] leading-snug text-dim">
                {trusted ? t("settings.certTrustedText") : t("settings.certUntrustedText")}
              </p>
            </div>
            <div className="flex shrink-0 flex-col gap-1.5">
              {!trusted && (
                <Button variant="primary" onClick={async () => (await attempt(api.trustCert, t("toast.certTrusted")), refresh())}>
                  {t("settings.trust")}
                </Button>
              )}
              <Button onClick={() => attempt(api.exportCert, (saved) => (saved ? t("toast.certSaved") : null))}>{t("settings.saveCopy")}</Button>
            </div>
          </div>
          <Row title={t("settings.decrypt")} text={t("settings.decryptText")}>
            <Switch checked={settings.decrypt} onChange={(v) => patch({ decrypt: v })} label={t("settings.decrypt")} />
          </Row>
          <div className="mt-3">
            <Field label={t("settings.bypass")} hint={t("settings.bypassHint")}>
              <textarea
                rows={3}
                className="field font-mono !text-[12px]"
                spellCheck={false}
                placeholder={"*.apple.com\nbank.example.com"}
                defaultValue={settings.bypass.join("\n")}
                onBlur={(e) => patch({ bypass: e.target.value.split("\n").map((l) => l.trim()).filter(Boolean) })}
              />
            </Field>
          </div>
          <Row title={t("settings.insecure")} text={t("settings.insecureText")}>
            <Switch checked={settings.insecureUpstream} onChange={(v) => patch({ insecureUpstream: v })} label={t("settings.insecure")} />
          </Row>
        </section>

        <section>
          <h3 className="mb-2.5 text-[13px] font-semibold">{t("settings.proxy")}</h3>
          <div className="grid grid-cols-2 gap-3">
            <Field label={t("settings.port")}>
              <input type="number" min={1} max={65535} className="field num" value={settings.port} onChange={(e) => patch({ port: Number(e.target.value) })} />
            </Field>
            <Field label={t("settings.bodyCap")}>
              <select className="field" value={settings.bodyCap} onChange={(e) => patch({ bodyCap: Number(e.target.value) })}>
                {[1, 4, 16, 64, 256].map((mb) => (
                  <option key={mb} value={mb * 1048576}>
                    {mb} MB
                  </option>
                ))}
              </select>
            </Field>
          </div>
          <Row title={t("settings.lan")} text={t("settings.lanText")}>
            <Switch checked={settings.allowLan} onChange={(v) => patch({ allowLan: v })} label={t("settings.lan")} />
          </Row>
          {settings.allowLan && (
            <div className="selectable mt-3 rounded-lg border border-line bg-bg p-3.5 text-[12.5px] leading-relaxed text-dim">
              {rich("settings.lanHelp", {
                addr: <span className="font-mono text-fg">{device ?? t("settings.lanAddrFallback", { port: settings.port })}</span>,
                url: <span className="font-mono text-fg">http://proxyx.cert</span>,
              })}
            </div>
          )}
        </section>

        <section>
          <h3 className="mb-2.5 text-[13px] font-semibold">{t("settings.updates")}</h3>
          <div className="flex items-center gap-3 rounded-lg border border-line bg-bg p-3.5">
            <div className="min-w-0 flex-1">
              <p className="num font-medium">{t("settings.version", { version: updater.current })}</p>
              {updater.version && updater.phase !== "checking" ? (
                <p className="mt-0.5 text-[12.5px] leading-snug text-accent">{t("update.available", { version: updater.version })}</p>
              ) : updater.upToDate ? (
                <p className="mt-0.5 text-[12.5px] leading-snug text-dim">{t("update.upToDate", { version: updater.current })}</p>
              ) : null}
            </div>
            {updater.version && updater.phase !== "checking" ? (
              <Button variant="primary" onClick={() => open("update")}>
                {t("toolbar.update", { version: updater.version })}
              </Button>
            ) : (
              <Button disabled={updater.phase === "checking"} onClick={() => void updater.check(true)}>
                {updater.phase === "checking" ? t("settings.checking") : t("settings.checkNow")}
              </Button>
            )}
          </div>
          <Row title={t("settings.autoUpdate")} text={t("settings.autoUpdateText")}>
            <Switch checked={updater.auto} onChange={updater.setAuto} label={t("settings.autoUpdate")} />
          </Row>
        </section>
      </div>
    </Modal>
  );
}

function Row({ title, text, children }: { title: string; text: string; children: React.ReactNode }) {
  return (
    <div className="mt-3 flex items-center gap-4">
      <div className="min-w-0 flex-1">
        <p className="font-medium">{title}</p>
        <p className="mt-0.5 text-[12.5px] leading-snug text-dim">{text}</p>
      </div>
      {children}
    </div>
  );
}
