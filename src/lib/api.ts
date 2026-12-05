import type { Batch, BodyView, Detail, Rule, SendSpec, Settings, Status, WsMessage } from "./types";

export interface Api {
  subscribe(onBatch: (b: Batch) => void): Promise<void>;
  status(): Promise<Status>;
  detail(id: number): Promise<Detail | null>;
  body(id: number, side: "req" | "res"): Promise<BodyView>;
  wsMessages(id: number, from: number): Promise<WsMessage[]>;
  clear(): Promise<void>;
  remove(ids: number[]): Promise<void>;
  setRecording(on: boolean): Promise<void>;
  getSettings(): Promise<Settings>;
  setSettings(settings: Settings): Promise<void>;
  getRules(): Promise<Rule[]>;
  setRules(rules: Rule[]): Promise<void>;
  setSystemProxy(on: boolean): Promise<void>;
  trustCert(): Promise<void>;
  exportCert(): Promise<boolean>;
  curl(id: number): Promise<string>;
  exportHar(ids: number[]): Promise<number>;
  replay(id: number): Promise<number>;
  send(spec: SendSpec): Promise<number>;
  version(): Promise<string>;
  /** Undo system changes before the app is replaced by an update. */
  prepareExit(): Promise<void>;
  restart(): Promise<void>;
}

export const inTauri = "__TAURI_INTERNALS__" in window;

async function tauriApi(): Promise<Api> {
  const { invoke, Channel } = await import("@tauri-apps/api/core");
  return {
    async subscribe(onBatch) {
      const channel = new Channel<Batch>();
      channel.onmessage = onBatch;
      await invoke("subscribe", { channel });
    },
    status: () => invoke("status"),
    detail: (id) => invoke("detail", { id }),
    body: (id, side) => invoke("body", { id, side }),
    wsMessages: (id, from) => invoke("ws_messages", { id, from }),
    clear: () => invoke("clear"),
    remove: (ids) => invoke("remove", { ids }),
    setRecording: (on) => invoke("set_recording", { on }),
    getSettings: () => invoke("get_settings"),
    setSettings: (settings) => invoke("set_settings", { settings }),
    getRules: () => invoke("get_rules"),
    setRules: (rules) => invoke("set_rules", { rules }),
    setSystemProxy: (on) => invoke("set_system_proxy", { on }),
    trustCert: () => invoke("trust_cert"),
    exportCert: () => invoke("export_cert"),
    curl: (id) => invoke("curl", { id }),
    exportHar: (ids) => invoke("export_har", { ids }),
    replay: (id) => invoke("replay", { id }),
    send: (spec) => invoke("send", { spec }),
    version: () => import("@tauri-apps/api/app").then((m) => m.getVersion()),
    prepareExit: () => invoke("prepare_exit"),
    restart: () => invoke("restart"),
  };
}

// Outside the desktop shell (plain `vite dev` in a browser) a simulated
// backend stands in, so the interface can be worked on without the proxy.
const ready: Promise<Api> = inTauri ? tauriApi() : import("./mock").then((m) => m.mockApi());

export const api: Api = new Proxy({} as Api, {
  get:
    (_, name: keyof Api) =>
    (...args: unknown[]) =>
      ready.then((impl) => (impl[name] as (...a: unknown[]) => unknown)(...args)),
});
