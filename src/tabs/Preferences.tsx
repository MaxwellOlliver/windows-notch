import { ChevronDown, ChevronUp } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { api, type Settings } from "../lib/api";
import { useLoad } from "../lib/hooks";
import { IconButton, useNotch } from "../lib/ui";
import { TABS } from "./tabs";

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

export function Preferences({ settings, onSaved }: { settings: Settings; onSaved: (settings: Settings) => void }) {
  const { attempt, notify } = useNotch();
  const { value: monitors = [] } = useLoad(api.listMonitors, notify);
  const [shortcut, setShortcut] = useState(settings.shortcut);

  // Lists and text fields need the keyboard, and it keeps the notch open while choosing.
  useEffect(() => void api.takeFocus(), []);

  const save = (change: Partial<Settings>) =>
    attempt(api.saveSettings({ ...settings, ...change }).then(onSaved));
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
      <section>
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
        <Field label="Keyboard shortcut" hint="Press Enter to save, leave empty for none">
          <input
            type="text" className="short" spellCheck={false} value={shortcut}
            onChange={(e) => setShortcut(e.target.value)}
            onBlur={() => void saveShortcut()}
            onKeyDown={(e) => e.key === "Enter" && void saveShortcut()}
          />
        </Field>
        <Field label="Start with Windows">{check("startWithWindows")}</Field>
        <Field label="Hide when an app is full screen">{check("hideInFullscreen")}</Field>
        <Field label="24-hour clock">{check("clock24h")}</Field>
        <Field label="Save clipboard history">{check("clipboardEnabled")}</Field>
        <Field label="Entries to keep">
          <select value={settings.clipboardLimit} onChange={(e) => void save({ clipboardLimit: +e.target.value })}>
            {[25, 50, 100, 200, 500].map((n) => <option key={n}>{n}</option>)}
          </select>
        </Field>
      </section>
      <section>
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
      </section>
    </div>
  );
}
