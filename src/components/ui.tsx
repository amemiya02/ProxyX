import { X } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type ButtonHTMLAttributes, type ReactNode } from "react";
import { useT } from "../lib/i18n";

export function cx(...parts: (string | false | null | undefined)[]): string {
  return parts.filter(Boolean).join(" ");
}

interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  label: string;
  active?: boolean;
}

export function IconButton({ label, active, className, children, ...rest }: IconButtonProps) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      aria-pressed={active}
      className={cx(
        "grid h-7 w-7 shrink-0 place-items-center rounded-md transition-colors disabled:opacity-40",
        active ? "bg-accent-soft text-accent" : "text-dim hover:bg-hover hover:text-fg",
        className,
      )}
      {...rest}
    >
      {children}
    </button>
  );
}

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: "primary" | "secondary" | "ghost" | "danger";
}

export function Button({ variant = "secondary", className, ...rest }: ButtonProps) {
  return (
    <button
      type="button"
      className={cx(
        "inline-flex h-7.5 shrink-0 items-center justify-center gap-1.5 rounded-[7px] px-3 text-[13px] font-medium transition-colors disabled:opacity-45",
        variant === "primary" && "bg-accent text-accent-fg hover:brightness-110",
        variant === "secondary" && "border border-line bg-raised text-fg hover:border-line-strong hover:bg-hover",
        variant === "ghost" && "text-dim hover:bg-hover hover:text-fg",
        variant === "danger" && "border border-line bg-raised text-error hover:border-error/50",
        className,
      )}
      {...rest}
    />
  );
}

export function Switch({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className={cx(
        "relative h-[18px] w-[30px] shrink-0 rounded-full transition-colors",
        checked ? "bg-accent" : "bg-line-strong",
      )}
    >
      <span
        className={cx(
          "absolute top-[2px] left-[2px] h-[14px] w-[14px] rounded-full bg-white shadow-sm transition-transform",
          checked && "translate-x-[12px]",
        )}
      />
    </button>
  );
}

export function Tabs<T extends string>({
  value,
  onChange,
  items,
}: {
  value: T;
  onChange: (v: T) => void;
  items: { id: T; label: string; badge?: string | number }[];
}) {
  return (
    <div role="tablist" className="flex items-center gap-0.5">
      {items.map((it) => (
        <button
          key={it.id}
          role="tab"
          type="button"
          aria-selected={value === it.id}
          onClick={() => onChange(it.id)}
          className={cx(
            "flex h-6.5 items-center gap-1.5 rounded-md px-2 text-[12.5px] transition-colors",
            value === it.id ? "bg-raised font-medium text-fg shadow-[inset_0_0_0_1px_var(--line)]" : "text-dim hover:text-fg",
          )}
        >
          {it.label}
          {it.badge !== undefined && it.badge !== 0 && it.badge !== "" && (
            <span className="num rounded-full bg-accent-soft px-1.5 text-[10.5px] leading-4 text-accent">{it.badge}</span>
          )}
        </button>
      ))}
    </div>
  );
}

export function Modal({
  title,
  onClose,
  children,
  footer,
  width = 560,
}: {
  title: string;
  onClose: () => void;
  children: ReactNode;
  footer?: ReactNode;
  width?: number;
}) {
  const t = useT();
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const el = ref.current;
    if (el && !el.open) {
      el.showModal();
      // Start on the dialog itself rather than ringing its close button.
      if (!el.querySelector("[autofocus]")) el.focus();
    }
  }, []);
  return (
    <dialog
      ref={ref}
      tabIndex={-1}
      onClose={onClose}
      onCancel={onClose}
      onMouseDown={(e) => e.target === ref.current && onClose()}
      style={{ width, boxShadow: "var(--shadow)" }}
      className="pop m-auto max-h-[86vh] outline-none max-w-[calc(100vw-48px)] overflow-hidden rounded-xl bg-panel p-0 text-fg backdrop:bg-black/45"
    >
      <div className="flex max-h-[86vh] flex-col">
        <header className="flex h-12 shrink-0 items-center justify-between border-b border-line pr-2.5 pl-5">
          <h2 className="text-[14px] font-semibold tracking-[-0.01em]">{title}</h2>
          <IconButton label={t("common.close")} onClick={onClose}>
            <X size={15} />
          </IconButton>
        </header>
        <div className="min-h-0 flex-1 overflow-auto">{children}</div>
        {footer && <footer className="flex shrink-0 items-center justify-end gap-2 border-t border-line px-5 py-3">{footer}</footer>}
      </div>
    </dialog>
  );
}

/** A persisted, draggable pane size. */
export function useSplit(key: string, initial: number, min: number, max: number, axis: "x" | "y", invert = false) {
  const [size, setSize] = useState(() => {
    const saved = Number(localStorage.getItem(`proxyx.split.${key}`));
    return saved >= min && saved <= max ? saved : initial;
  });
  const onPointerDown = useCallback(
    (e: React.PointerEvent) => {
      e.preventDefault();
      const start = axis === "x" ? e.clientX : e.clientY;
      const from = size;
      let last = from;
      const move = (ev: PointerEvent) => {
        const delta = (axis === "x" ? ev.clientX : ev.clientY) - start;
        last = Math.min(max, Math.max(min, from + (invert ? -delta : delta)));
        setSize(last);
      };
      const up = () => {
        window.removeEventListener("pointermove", move);
        window.removeEventListener("pointerup", up);
        document.body.style.cursor = "";
        localStorage.setItem(`proxyx.split.${key}`, String(Math.round(last)));
      };
      document.body.style.cursor = axis === "x" ? "col-resize" : "row-resize";
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", up);
    },
    [axis, invert, key, max, min, size],
  );
  return [size, onPointerDown] as const;
}

export function Divider({ axis, onPointerDown }: { axis: "x" | "y"; onPointerDown: (e: React.PointerEvent) => void }) {
  return (
    <div
      role="separator"
      aria-orientation={axis === "x" ? "vertical" : "horizontal"}
      onPointerDown={onPointerDown}
      className={cx(
        "group relative z-10 shrink-0 bg-line",
        axis === "x" ? "w-px cursor-col-resize" : "h-px cursor-row-resize",
      )}
    >
      <div
        className={cx(
          "absolute bg-accent opacity-0 transition-opacity group-hover:opacity-100",
          axis === "x" ? "inset-y-0 -left-px w-[3px]" : "inset-x-0 -top-px h-[3px]",
        )}
      />
      <div className={cx("absolute", axis === "x" ? "inset-y-0 -left-1.5 w-3" : "inset-x-0 -top-1.5 h-3")} />
    </div>
  );
}

export function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="block">
      <span className="mb-1.5 block text-[12.5px] font-medium text-fg">{label}</span>
      {children}
      {hint && <span className="mt-1.5 block text-[12px] leading-snug text-dim">{hint}</span>}
    </label>
  );
}
