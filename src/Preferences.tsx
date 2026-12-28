import { getCurrentWindow } from "@tauri-apps/api/window";
import { ChevronDown, ChevronUp, ClipboardList, LayoutPanelTop, Minus, Palette, SlidersHorizontal, X } from "lucide-react";
import { type CSSProperties, type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { api, type Settings } from "./lib/api";
import { useLoad, useTauriEvent, useTime } from "./lib/hooks";
import { Blocks, type Icon, IconButton, Mark, Message, type Notice, Waiting } from "./lib/ui";
import { TABS } from "./tabs/tabs";

const ACCENTS = [
  { color: "#7cc4ff", name: "Sky" },
  { color: "#8be0a4", name: "Mint" },
  { color: "#ffb86b", name: "Apricot" },
  { color: "#ff8fa3", name: "Rose" },
  { color: "#c4a7ff", name: "Lavender" },
  { color: "#f2f2f2", name: "White" },
];

interface PageProps {
  settings: Settings;
  /** Resolves to whether the change was saved. */
  save: (change: Partial<Settings>) => Promise<boolean>;
}

const CATEGORIES: { label: string; icon: Icon; page: (props: PageProps & { onError: (error: unknown) => void }) => ReactNode }[] = [
  { label: "General", icon: SlidersHorizontal, page: General },
  { label: "Appearance", icon: Palette, page: Appearance },
  { label: "Tabs", icon: LayoutPanelTop, page: Tabs },
  { label: "Clipboard", icon: ClipboardList, page: Clipboard },
];

/** Everything in the settings window. */
export function PreferencesWindow() {
  const { value: settings, setValue: setSettings, error, retry } = useLoad(api.getSettings, () => {});
  const [index, setIndex] = useState(0);
  const [notice, setNotice] = useState<Notice | null>(null);
  const fail = useCallback((reason: unknown) => setNotice({ text: String(reason), kind: "error" }), []);
  const clear = useCallback(() => setNotice(null), []);
  // The tray can change settings too.
  useTauriEvent<Settings>("settings", setSettings);

  const appWindow = getCurrentWindow();
  // Not Tauri's drag attribute, because that also maximizes on a double click.
  const drag = (e: React.MouseEvent) => e.button === 0 && void appWindow.startDragging().catch(fail);
  // Quick changes wait for each other, so none is saved over by an older copy of the settings.
  const latest = useRef(settings);
  useEffect(() => {
    latest.current = settings;
  }, [settings]);
  const saving = useRef<Promise<unknown>>(Promise.resolve());
  const save = (change: Partial<Settings>) => {
    const result = saving.current.then(async () => {
      try {
        latest.current = await api.saveSettings({ ...latest.current!, ...change });
        setSettings(latest.current);
        clear();
        return true;
      } catch (reason) {
        fail(reason);
        return false;
      }
    });
    saving.current = result;
    return result;
  };
  const { label, page: Page } = CATEGORIES[index];

  return (
    <main className="settings-window" style={settings && ({ "--accent": settings.accent } as CSSProperties)}>
      <aside className="sidebar">
        <h1 onMouseDown={drag}>Settings</h1>
        <div className="categories">
          <Mark index={index} />
          {CATEGORIES.map(({ label, icon: Glyph }, i) => (
            <button
              key={label} type="button" aria-current={i === index ? "page" : undefined}
              onClick={() => {
                setIndex(i);
                clear();
              }}
            >
              <Glyph size={16} /> {label}
            </button>
          ))}
        </div>
      </aside>
      <section className="settings-page">
        <header className="title-bar">
          <h2 onMouseDown={drag}>{label}</h2>
          <IconButton icon={Minus} label="Minimize" onClick={() => void appWindow.minimize().catch(fail)} />
          <IconButton icon={X} label="Close" className="close" onClick={() => void appWindow.close().catch(fail)} />
        </header>
        <div className="preferences" key={label}>
          {settings ? (
            <Page settings={settings} save={save} onError={fail} />
          ) : (
            <Waiting what="your settings" error={error} retry={() => void retry()}><Blocks className="field-blocks" count={2} /></Waiting>
          )}
        </div>
        {notice && <Message notice={notice} onDone={clear} />}
      </section>
    </main>
  );
}

function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="field">
      <span>
        {label}
        {hint && <small>{hint}</small>}
      </span>
      {children}
    </label>
  );
}

function Switch({ checked, onChange }: { checked: boolean; onChange: (checked: boolean) => void }) {
  return <input type="checkbox" className="switch" checked={checked} onChange={(e) => onChange(e.target.checked)} />;
}

function General({ settings, save, onError }: PageProps & { onError: (error: unknown) => void }) {
  const { value: monitors = [] } = useLoad(api.listMonitors, onError);
  const [shortcut, setShortcut] = useState(settings.shortcut);
  const saveShortcut = async () => {
    if (shortcut !== settings.shortcut && !(await save({ shortcut }))) setShortcut(settings.shortcut);
  };
  return (
    <>
      <div className="group">
        <div className="field">
          <span id="open-on">Open the notch</span>
          <span className="choices" role="radiogroup" aria-labelledby="open-on">
            {([["hover", "On hover"], ["click", "On click"]] as const).map(([value, name]) => (
              <label key={value}>
                <input type="radio" name="open-on" checked={settings.openOn === value} onChange={() => void save({ openOn: value })} />
                {name}
              </label>
            ))}
          </span>
        </div>
        <Field label="Keyboard shortcut" hint="Opens the notch from any app. Leave empty for none.">
          <input
            type="text" className="short" spellCheck={false} value={shortcut}
            onChange={(e) => setShortcut(e.target.value)}
            onBlur={() => void saveShortcut()}
            onKeyDown={(e) => e.key === "Enter" && void saveShortcut()}
          />
        </Field>
        {monitors.length > 1 && (
          <Field label="Show on">
            <select value={settings.monitor ?? ""} onChange={(e) => void save({ monitor: e.target.value || null })}>
              <option value="">Main display</option>
              {monitors.map((m) => <option key={m.name} value={m.name}>{m.label}</option>)}
            </select>
          </Field>
        )}
      </div>
      <div className="group">
        <Field label="Start with Windows">
          <Switch checked={settings.startWithWindows} onChange={(startWithWindows) => void save({ startWithWindows })} />
        </Field>
        <Field label="Hide when an app is full screen" hint="Stays out of the way of games and videos.">
          <Switch checked={settings.hideInFullscreen} onChange={(hideInFullscreen) => void save({ hideInFullscreen })} />
        </Field>
      </div>
    </>
  );
}

function Appearance({ settings, save }: PageProps) {
  const time = useTime(settings.clock24h);
  return (
    <>
      <div className="preview" aria-hidden>
        <div><div className="summary idle">{time}</div></div>
        <div className="playing">
          <div className="summary">
            <span className="dot" />
            <span className="title">Now playing</span>
            <span className="bars">
              {[0.55, 1, 0.75, 0.35].map((level) => <i key={level} style={{ "--level": level } as CSSProperties} />)}
            </span>
          </div>
        </div>
      </div>
      <div className="group">
        <div className="field">
          <span>Accent color</span>
          <span className="swatches">
            {ACCENTS.map(({ color, name }) => (
              <button
                key={color} type="button" title={name} aria-label={name} aria-pressed={settings.accent === color}
                style={{ background: color }} onClick={() => void save({ accent: color })}
              />
            ))}
          </span>
        </div>
        <Field label="24-hour clock">
          <Switch checked={settings.clock24h} onChange={(clock24h) => void save({ clock24h })} />
        </Field>
      </div>
    </>
  );
}

function Tabs({ settings, save }: PageProps) {
  const { tabs } = settings;
  const move = (index: number, by: number) => {
    const next = [...tabs];
    next.splice(index + by, 0, ...next.splice(index, 1));
    void save({ tabs: next });
  };
  const shown = tabs.filter((tab) => tab.visible).length;
  return (
    <ul className="group tab-order">
      {tabs.map((tab, index) => {
        const { label, icon: Glyph } = TABS[tab.id];
        return (
          <li key={tab.id} className={tab.visible ? undefined : "hidden"}>
            <Glyph size={16} />
            <span>{label}</span>
            <IconButton icon={ChevronUp} label={`Move ${label} up`} size={16} disabled={index === 0} onClick={() => move(index, -1)} />
            <IconButton icon={ChevronDown} label={`Move ${label} down`} size={16} disabled={index === tabs.length - 1} onClick={() => move(index, 1)} />
            <input
              type="checkbox" className="switch" aria-label={`Show ${label}`} checked={tab.visible}
              // The notch needs at least one tab.
              disabled={tab.visible && shown === 1}
              onChange={(e) => void save({ tabs: tabs.map((t) => (t.id === tab.id ? { ...t, visible: e.target.checked } : t)) })}
            />
          </li>
        );
      })}
    </ul>
  );
}

function Clipboard({ settings, save }: PageProps) {
  return (
    <div className="group">
      <Field label="Save clipboard history" hint="Keeps the text and pictures you copy on this PC, encrypted.">
        <Switch checked={settings.clipboardEnabled} onChange={(clipboardEnabled) => void save({ clipboardEnabled })} />
      </Field>
      <Field label="Entries to keep" hint="Pinned entries always stay.">
        <select value={settings.clipboardLimit} onChange={(e) => void save({ clipboardLimit: +e.target.value })}>
          {[25, 50, 100, 200, 500].map((n) => <option key={n}>{n}</option>)}
        </select>
      </Field>
    </div>
  );
}
