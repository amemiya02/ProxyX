import { useState } from "react";
import { api } from "../lib/api";
import { useT } from "../lib/i18n";
import type { Headers } from "../lib/types";
import { attempt, useUi } from "../lib/ui";
import { Button, Field, Modal } from "./ui";

export function ComposeDialog() {
  const t = useT();
  const open = useUi((s) => s.open);
  const select = useUi((s) => s.select);
  const draft = useUi((s) => s.draft);
  const [method, setMethod] = useState(draft?.method ?? "GET");
  const [url, setUrl] = useState(draft?.url ?? "");
  const [headers, setHeaders] = useState(draft?.headers ?? "accept: */*");
  const [body, setBody] = useState(draft?.body ?? "");

  const send = async () => {
    const list: Headers = headers
      .split("\n")
      .filter((l) => l.includes(":"))
      .map((l) => [l.slice(0, l.indexOf(":")).trim(), l.slice(l.indexOf(":") + 1).trim()]);
    const id = await attempt(() => api.send({ method, url: url.trim(), headers: list, body }));
    if (id !== undefined) {
      open(null);
      // The new session reaches the list a moment later; select it then.
      setTimeout(() => select(id), 80);
    }
  };

  return (
    <Modal
      title={draft ? t("compose.edit") : t("compose.new")}
      width={680}
      onClose={() => open(null)}
      footer={
        <>
          <Button variant="ghost" onClick={() => open(null)}>
            {t("common.cancel")}
          </Button>
          <Button variant="primary" disabled={!url.trim()} onClick={send}>
            {t("compose.send")}
          </Button>
        </>
      }
    >
      <form
        className="space-y-4 p-5"
        onSubmit={(e) => {
          e.preventDefault();
          void send();
        }}
      >
        <div className="flex gap-2">
          <select aria-label={t("compose.method")} className="field !w-28 font-mono !text-[12px] font-semibold" value={method} onChange={(e) => setMethod(e.target.value)}>
            {["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"].map((m) => (
              <option key={m}>{m}</option>
            ))}
          </select>
          <input aria-label="URL" autoFocus className="field font-mono !text-[12px]" spellCheck={false} placeholder="https://api.example.com/v1/users" value={url} onChange={(e) => setUrl(e.target.value)} />
        </div>
        <Field label={t("compose.headers")} hint={t("compose.headersHint")}>
          <textarea rows={6} className="field font-mono !text-[12px]" spellCheck={false} value={headers} onChange={(e) => setHeaders(e.target.value)} />
        </Field>
        <Field label={t("compose.body")}>
          <textarea rows={8} className="field font-mono !text-[12px]" spellCheck={false} value={body} onChange={(e) => setBody(e.target.value)} />
        </Field>
      </form>
    </Modal>
  );
}
