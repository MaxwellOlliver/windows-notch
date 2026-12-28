import { createContext, type ComponentType, type CSSProperties, type ReactNode, useContext, useEffect, useState } from "react";
import { api } from "./api";

/** A Lucide icon, or one of our own that takes the same basics. */
export type Icon = ComponentType<{ size?: number | string; strokeWidth?: number | string }>;

interface NotchContext {
  /** Shows a short message at the bottom of the open notch. */
  notify: (message: unknown) => void;
  /** Runs a command and shows its error, if any. Resolves to whether it worked. */
  attempt: (action: Promise<unknown>) => Promise<boolean>;
  /** Closes the notch. Resolves once the keyboard is back with the previous window. */
  close: () => Promise<void>;
}

export const NotchContext = createContext<NotchContext | null>(null);

export function useNotch() {
  const context = useContext(NotchContext);
  if (!context) throw new Error("useNotch needs a NotchContext");
  return context;
}

export function IconButton(props: {
  icon: Icon;
  label: string;
  onClick: () => void;
  active?: boolean;
  disabled?: boolean;
  size?: number;
  className?: string;
}) {
  const { icon: Glyph, label, active, size = 16, className = "" } = props;
  return (
    <button
      type="button"
      className={`icon-button ${className}`}
      title={label}
      aria-label={label}
      aria-pressed={active}
      disabled={props.disabled}
      onClick={props.onClick}
    >
      <Glyph size={size} />
    </button>
  );
}

export function Slider(props: {
  label: string;
  value: number;
  max?: number;
  disabled?: boolean;
  onChange: (value: number) => void;
  onCommit?: (value: number) => void;
}) {
  const { value, max = 100, onCommit } = props;
  const commit = onCommit && ((e: { currentTarget: HTMLInputElement }) => onCommit(+e.currentTarget.value));
  return (
    <input
      type="range"
      className="slider"
      aria-label={props.label}
      min={0}
      max={max}
      value={value}
      disabled={props.disabled}
      style={{ "--fill": `${max ? (value / max) * 100 : 0}%` } as CSSProperties}
      onChange={(e) => props.onChange(+e.target.value)}
      onPointerUp={commit}
      onKeyUp={commit}
    />
  );
}

/** A text field that borrows the keyboard from the active window while it is in use. */
export function SearchField(props: { value: string; placeholder: string; onChange: (value: string) => void }) {
  return (
    <input
      className="search"
      type="text"
      spellCheck={false}
      value={props.value}
      placeholder={props.placeholder}
      aria-label={props.placeholder}
      onPointerDown={() => void api.takeFocus()}
      onChange={(e) => props.onChange(e.target.value)}
    />
  );
}

export function Empty(props: { icon: Icon; title: string; children?: ReactNode }) {
  const Glyph = props.icon;
  return (
    <div className="empty">
      <Glyph size={26} strokeWidth={1.5} />
      <strong>{props.title}</strong>
      {props.children && <span>{props.children}</span>}
    </div>
  );
}

const icons = new Map<string, string>();

/** Loads an icon once it is mounted and remembers it for next time. */
export function RemoteIcon(props: { id: string; load: () => Promise<string>; fallback: Icon }) {
  const { id, load, fallback: Fallback } = props;
  const [source, setSource] = useState(() => icons.get(id));
  useEffect(() => {
    const known = icons.get(id);
    setSource(known);
    if (known) return;
    let live = true;
    load().then(
      (url) => {
        icons.set(id, url);
        if (live) setSource(url);
      },
      () => {}, // No icon is normal for some items, and the fallback covers it.
    );
    return () => {
      live = false;
    };
    // `load` is a new closure on every render, and `id` decides what it loads.
  }, [id]);
  return source ? <img className="remote-icon" src={source} alt="" draggable={false} /> : <Fallback size={24} strokeWidth={1.5} />;
}
