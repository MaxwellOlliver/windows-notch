import { createContext, type ComponentType, type CSSProperties, type ReactNode, useContext, useEffect, useId, useRef, useState } from "react";
import { Check, Search, TriangleAlert } from "lucide-react";
import { api } from "./api";
import { useLoad } from "./hooks";

/** A Lucide icon, or one of our own that takes the same basics. */
export type Icon = ComponentType<{ size?: number | string; strokeWidth?: number | string }>;

export interface Notice {
  text: string;
  kind: "error" | "done";
}

interface NotchContext {
  /** Shows a short message below the notch's content. An error, unless told otherwise. */
  notify: (message: unknown, kind?: Notice["kind"]) => void;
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
      data-tip={label}
      aria-label={label}
      aria-pressed={active}
      disabled={props.disabled}
      onClick={props.onClick}
    >
      <Glyph size={size} />
    </button>
  );
}

/** The background of the tab or category in use. Its front edge leads and its back edge follows, so it stretches on the way. */
export function Mark({ index }: { index: number }) {
  const [move, setMove] = useState({ index, back: false });
  if (move.index !== index) setMove({ index, back: index < move.index });
  return <span className={`mark ${move.back ? "back" : ""}`} style={{ "--tab": index } as CSSProperties} />;
}

interface SliderProps {
  label: string;
  value: number;
  max?: number;
  disabled?: boolean;
  onChange: (value: number) => void;
  onCommit?: (value: number) => void;
}

const fill = (value: number, max = 100) => ({ "--fill": `${max ? (value / max) * 100 : 0}%` }) as CSSProperties;

/** A thin line that thickens under the mouse, for a position in time. */
export function Slider(props: SliderProps) {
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
      style={fill(value, max)}
      onChange={(e) => props.onChange(+e.target.value)}
      onPointerUp={commit}
      onKeyUp={commit}
    />
  );
}

/** A capsule that fills up, with its name and percentage inside. */
export function LevelSlider(props: { label: string; name?: string; icon?: ReactNode; value: number; muted?: boolean; onChange: (value: number) => void }) {
  const { label, name = label, icon, value, muted } = props;
  return (
    <div className={`level ${muted ? "muted" : ""}`} data-name={name} style={fill(value)}>
      <input type="range" aria-label={label} min={0} max={100} value={value} onChange={(e) => props.onChange(+e.target.value)} />
      <span className="level-name">{icon}<span>{name}</span></span>
      <output>{muted ? "Muted" : value}</output>
    </div>
  );
}

/** A few options side by side, with one in use. */
export function Choices<T extends string>(props: { label: string; value: T; options: [value: T, name: string][]; onChange: (value: T) => void }) {
  const group = useId();
  return (
    <span className="choices" role="radiogroup" aria-label={props.label}>
      {props.options.map(([value, name]) => (
        <label key={value}>
          <input type="radio" name={group} checked={props.value === value} onChange={() => props.onChange(value)} />
          {name}
        </label>
      ))}
    </span>
  );
}

/** A text field that borrows the keyboard from the active window while it is in use. */
export function SearchField(props: { value: string; placeholder: string; onChange: (value: string) => void }) {
  return (
    <label className="search">
      <Search size={15} />
      <input
        type="text"
        spellCheck={false}
        value={props.value}
        placeholder={props.placeholder}
        aria-label={props.placeholder}
        onPointerDown={() => void api.takeFocus()}
        onChange={(e) => props.onChange(e.target.value)}
      />
    </label>
  );
}

export function Empty(props: { icon: Icon; title: string; tone?: "error"; busy?: boolean; action?: ReactNode; children?: ReactNode }) {
  const Glyph = props.icon;
  return (
    <div className={`empty ${props.tone ?? ""}`} role={props.tone === "error" ? "alert" : undefined}>
      <span className={`disc ${props.busy ? "busy" : ""}`}><Glyph size={24} strokeWidth={1.5} /></span>
      <strong>{props.title}</strong>
      {props.children && <span>{props.children}</span>}
      {props.action}
    </div>
  );
}

/** Loads what a tab shows. The first failure belongs to `Waiting`, and later ones become a message. */
export function useTabLoad<T>(load: () => Promise<T>, everyMs?: number) {
  const { notify } = useNotch();
  const loaded = useRef(false);
  const result = useLoad(load, (error) => loaded.current && notify(error), everyMs);
  useEffect(() => {
    loaded.current = result.value !== undefined;
  });
  return result;
}

/** Fills a tab until its content is there: placeholders in its shape, or what went wrong. */
export function Waiting(props: { what: string; error?: string; retry: () => void; children: ReactNode }) {
  if (props.error === undefined) {
    return <div className="skeleton" role="status" aria-label={`Loading ${props.what}`}>{props.children}</div>;
  }
  return (
    <Empty
      icon={TriangleAlert} tone="error" title={`Could not load ${props.what}`}
      action={<button type="button" className="main-button" onClick={props.retry}>Try again</button>}
    >
      {props.error}
    </Empty>
  );
}

/** Placeholder blocks. The order sets when each one pulses. */
export function Blocks({ count, className }: { count: number; className: string }) {
  return (
    <div className={className}>
      {Array.from({ length: count }, (_, i) => <i key={i} style={{ "--order": i } as CSSProperties} />)}
    </div>
  );
}

const READING_TIME = { error: 8000, done: 3000 };

/** Goes away by itself, but not while the mouse is on it. */
export function Message({ notice, onDone }: { notice: Notice; onDone: () => void }) {
  const [reading, setReading] = useState(false);
  useEffect(() => {
    if (reading) return;
    const timer = setTimeout(onDone, READING_TIME[notice.kind]);
    return () => clearTimeout(timer);
  }, [notice, reading, onDone]);
  return (
    <p
      className={`message ${notice.kind}`} role={notice.kind === "error" ? "alert" : "status"} data-name={notice.text}
      onPointerEnter={() => setReading(true)} onPointerLeave={() => setReading(false)}
    >
      {notice.kind === "error" ? <TriangleAlert size={15} /> : <Check size={15} />}
      <span>{notice.text}</span>
    </p>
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
