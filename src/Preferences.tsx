import { getCurrentWindow } from "@tauri-apps/api/window";
import { ChevronDown, ChevronUp, Minus, X } from "lucide-react";
import { type CSSProperties, type ReactNode, useCallback, useEffect, useState } from "react";
import { api, type Settings } from "./lib/api";
import { useLoad, useTauriEvent } from "./lib/hooks";
import { IconButton, Message, type Notice } from "./lib/ui";
import { TABS } from "./tabs/tabs";

const ACCENTS = ["#7cc4ff", "#8be0a4", "#ffb86b", "#ff8fa3", "#c4a7ff", "#f2f2f2"];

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

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section>
      <h2>{title}</h2>
      <div className="group">{children}</div>
    </section>
  );
}

/** Stands in for the Windows title bar, which this window does not have. */
function TitleBar({ onError }: { onError: (error: unknown) => void }) {
  const appWindow = getCurrentWindow();
  return (
    <header className="title-bar">
      {/* Not Tauri's drag attribute, because that also maximizes on a double click. */}
      <h1 onMouseDown={(e) => e.button === 0 && void appWindow.startDragging().catch(onError)}>Settings</h1>
      <IconButton icon={Minus} label="Minimize" onClick={() => void appWindow.minimize().catch(onError)} />
      <IconButton icon={X} label="Close" className="close" onClick={() => void appWindow.close().catch(onError)} />
    </header>
  );
}

/** Everything in the settings window. */
export function PreferencesWindow() {
  const [settings, setSettings] = useState<Settings>();
  const [message, setMessage] = useState<Notice | null>(null);
  const notify = useCallback((text: string | null) => setMessage(text === null ? null : { text, kind: "error" }), []);
  const fail = useCallback((error: unknown) => notify(String(error)), [notify]);
  const clearMessage = useCallback(() => notify(null), [notify]);

  useEffect(() => void api.getSettings().then(setSettings, fail), [fail]);
  // The tray can change settings too.
  useTauriEvent<Settings>("settings", setSettings);

  return (
    <main className="settings-window" style={settings && ({ "--accent": settings.accent } as CSSProperties)}>
      <TitleBar onError={fail} />
      {settings && <Preferences settings={settings} onSaved={setSettings} notify={notify} />}
      {message && <Message notice={message} onDone={clearMessage} />}
    </main>
  );
}

function Preferences({ settings, onSaved, notify }: {
  settings: Settings;
  onSaved: (settings: Settings) => void;
  notify: (message: string | null) => void;
}) {
  const { value: monitors = [] } = useLoad(api.listMonitors, (error) => notify(String(error)));
  const [shortcut, setShortcut] = useState(settings.shortcut);

  /** Resolves to whether the change was saved. */
  const save = async (change: Partial<Settings>) => {
    try {
      onSaved(await api.saveSettings({ ...settings, ...change }));
      notify(null);
      return true;
    } catch (error) {
      notify(String(error));
      return false;
    }
  };
  const check = (key: "hideInFullscreen" | "startWithWindows" | "clock24h" | "clipboardEnabled") => (
    <input type="checkbox" className="switch" checked={settings[key]} onChange={(e) => void save({ [key]: e.target.checked })} />
  );
  const move = (index: number, by: number) => {
    const tabs = [...settings.tabs];
    tabs.splice(index + by, 0, ...tabs.splice(index, 1));
    void save({ tabs });
  };
  const saveShortcut = async () => {
    if (shortcut !== settings.shortcut && !(await save({ shortcut }))) setShortcut(settings.shortcut);
  };


  return (
    <div className="preferences">
      <div className="column">
        <Group title="General">
          <Field label="Open when I">
            <select value={settings.openOn} onChange={(e) => void save({ openOn: e.target.value as Settings["openOn"] })}>
              <option value="hover">hover over it</option>
              <option value="click">click it</option>
            </select>
          </Field>
          {monitors.length > 1 && (
            <Field label="Show on">
              <select value={settings.monitor ?? ""} onChange={(e) => void save({ monitor: e.target.value || null })}>
                <option value="">Main display</option>
                {monitors.map((m) => <option key={m.name} value={m.name}>{m.label}</option>)}
              </select>
            </Field>
          )}
          <Field label="Keyboard shortcut" hint="Leave empty for none">
            <input
              type="text" className="short" spellCheck={false} value={shortcut}
              onChange={(e) => setShortcut(e.target.value)}
              onBlur={() => void saveShortcut()}
              onKeyDown={(e) => e.key === "Enter" && void saveShortcut()}
            />
          </Field>
          <Field label="Start with Windows">{check("startWithWindows")}</Field>
          <Field label="Hide when an app is full screen">{check("hideInFullscreen")}</Field>
        </Group>
        <Group title="Clipboard">
          <Field label="Save clipboard history">{check("clipboardEnabled")}</Field>
          <Field label="Entries to keep">
            <select value={settings.clipboardLimit} onChange={(e) => void save({ clipboardLimit: +e.target.value })}>
              {[25, 50, 100, 200, 500].map((n) => <option key={n}>{n}</option>)}
            </select>
          </Field>
        </Group>
      </div>
      <div className="column">
        <Group title="Appearance">
          <Field label="24-hour clock">{check("clock24h")}</Field>
          <div className="field">
            <span>Accent color</span>
            <span className="swatches">
              {ACCENTS.map((color) => (
                <button
                  key={color} type="button" aria-label={`Accent ${color}`} aria-pressed={settings.accent === color}
                  style={{ background: color }} onClick={() => void save({ accent: color })}
                />
              ))}
            </span>
          </div>
        </Group>
        <Group title="Tabs">
          <ul className="tab-order">
            {settings.tabs.map((tab, index) => {
              const { label, icon: Icon } = TABS[tab.id];
              return (
                <li key={tab.id}>
                  <Icon size={15} />
                  <span>{label}</span>
                  <IconButton icon={ChevronUp} label={`Move ${label} up`} size={14} disabled={index === 0} onClick={() => move(index, -1)} />
                  <IconButton icon={ChevronDown} label={`Move ${label} down`} size={14} disabled={index === settings.tabs.length - 1} onClick={() => move(index, 1)} />
                  <input
                    type="checkbox" className="switch" aria-label={`Show ${label}`} checked={tab.visible}
                    onChange={(e) =>
                      void save({ tabs: settings.tabs.map((t) => (t.id === tab.id ? { ...t, visible: e.target.checked } : t)) })
                    }
                  />
                </li>
              );
            })}
          </ul>
        </Group>
      </div>
    </div>
  );
}
