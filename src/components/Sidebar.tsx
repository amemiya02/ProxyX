import { Globe, Layers } from "lucide-react";
import { useMemo, useState } from "react";
import { num, useT } from "../lib/i18n";
import { sessions, useSessionsVersion } from "../lib/sessions";
import { cx } from "./ui";

export function Sidebar() {
  const version = useSessionsVersion();
  const t = useT();
  const [query, setQuery] = useState("");
  const active = sessions.filter.host;
  const hosts = useMemo(() => {
    const q = query.trim().toLowerCase();
    return [...sessions.hosts.entries()]
      .filter(([h]) => !q || h.toLowerCase().includes(q))
      .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [version, query]);

  return (
    <nav aria-label={t("sidebar.hosts")} className="flex h-full min-h-0 flex-col bg-bg">
      <div className="p-2 pb-1">
        <input
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={t("sidebar.find")}
          spellCheck={false}
          className="field !h-7 !bg-panel !text-[12px]"
        />
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-1.5 pb-2">
        <Item icon={<Layers size={13} />} label={t("sidebar.all")} count={sessions.all.length} active={active === null} onClick={() => sessions.setFilter({ host: null })} />
        <div className="mx-1.5 my-1 h-px bg-line" />
        {hosts.map(([host, count]) => (
          <Item
            key={host}
            icon={<Globe size={13} />}
            label={host}
            count={count}
            active={active === host}
            onClick={() => sessions.setFilter({ host: active === host ? null : host })}
          />
        ))}
        {hosts.length === 0 && <p className="px-2 py-3 text-[12px] text-faint">{query ? t("sidebar.noMatch") : t("sidebar.empty")}</p>}
      </div>
    </nav>
  );
}

function Item({ icon, label, count, active, onClick }: { icon: React.ReactNode; label: string; count: number; active: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={label}
      className={cx(
        "flex h-[26px] w-full items-center gap-2 rounded-md px-2 text-left text-[12.5px] transition-colors",
        active ? "bg-accent-soft text-fg" : "text-dim hover:bg-hover hover:text-fg",
      )}
    >
      <span className={active ? "text-accent" : "text-faint"}>{icon}</span>
      <span className="min-w-0 flex-1 truncate">{label}</span>
      <span className="num text-[11px] text-faint">{num(count)}</span>
    </button>
  );
}
