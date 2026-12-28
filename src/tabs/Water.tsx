import { Minus, Plus } from "lucide-react";
import { useState } from "react";
import { api, type Settings, type WaterAction, type WaterState } from "../lib/api";
import { timeOfDay, useNow } from "../lib/hooks";
import { Choices, IconButton, useNotch } from "../lib/ui";
import { Glass } from "./Glass";

const DAY = 24 * 60;
const clamp = (value: number, max: number) => Math.min(Math.max(value, 1), max);

/** "1 h 20 min", rounded up so it never says 0. */
function duration(ms: number) {
  const minutes = Math.max(1, Math.ceil(ms / 60_000));
  const hours = Math.floor(minutes / 60);
  return [hours && `${hours} h`, minutes % 60 && `${minutes % 60} min`].filter(Boolean).join(" ");
}

export function Water({ water, settings, save }: {
  water: WaterState;
  settings: Settings;
  save: (change: Partial<Settings>) => void;
}) {
  const { attempt } = useNotch();
  useNow(1000); // Draws the countdown again every second.
  const { dueAt, waiting } = water;
  const on = settings.waterReminder;
  const left = dueAt === null ? 0 : Math.max(0, dueAt - Date.now());
  const act = (type: WaterAction["type"]) => void attempt(api.waterAction({ type }));

  // Drains from one glass to the next. It is full and ready while reminders are off.
  const level = on ? Math.min(1, left / (settings.waterMinutes * 60_000)) : 1;

  return (
    <div className="water">
      <Glass level={level} />
      <div className="water-side">
        <h1>{waiting ? "Time to drink water" : on ? `Next glass in ${duration(left)}` : "Drink more water"}</h1>
        <p>
          {waiting ? "The timer starts again when you answer."
            : dueAt !== null ? `At ${timeOfDay(dueAt, settings.clock24h)}`
            : "Choose how often the notch should remind you."}
        </p>
        <Interval minutes={settings.waterMinutes} onChange={(waterMinutes) => save({ waterMinutes })} />
        <div className="water-actions">
          {on ? (
            <>
              <button type="button" className="main-button" onClick={() => act("drank")}>I drank water</button>
              {waiting && <button type="button" className="text-button" onClick={() => act("later")}>In 10 min</button>}
              <button type="button" className="text-button stop" onClick={() => save({ waterReminder: false })}>Stop reminders</button>
            </>
          ) : (
            <button type="button" className="main-button" onClick={() => save({ waterReminder: true })}>Start reminders</button>
          )}
        </div>
      </div>
    </div>
  );
}

function Interval({ minutes, onChange }: { minutes: number; onChange: (minutes: number) => void }) {
  const [unit, setUnit] = useState<"minutes" | "hours">(minutes % 60 ? "minutes" : "hours");
  // What is being typed. It may be empty for a moment, which is not worth saving.
  const [draft, setDraft] = useState<string | null>(null);
  // Another window can set an interval that is no whole number of hours.
  const hours = unit === "hours" && minutes % 60 === 0;
  const size = hours ? 60 : 1;
  const max = DAY / size;
  const value = minutes / size;
  const step = hours ? 1 : 5;
  const set = (next: number) => onChange(clamp(next, max) * size);

  return (
    <div className="interval">
      <span>Every</span>
      <div className="stepper">
        <IconButton icon={Minus} label="Shorter" disabled={value <= 1} onClick={() => set(Math.ceil(value / step) * step - step)} />
        <input
          type="text" inputMode="numeric" aria-label={`Number of ${unit}`} maxLength={4} value={draft ?? value}
          onPointerDown={() => void api.takeFocus()}
          onChange={(e) => {
            const text = e.target.value.replace(/\D/g, "");
            setDraft(text);
            if (+text > 0) set(+text);
          }}
          onBlur={() => setDraft(null)}
        />
        <IconButton icon={Plus} label="Longer" disabled={value >= max} onClick={() => set(Math.floor(value / step) * step + step)} />
      </div>
      <Choices
        label="Unit" value={hours ? "hours" : "minutes"} options={[["minutes", !hours && value === 1 ? "minute" : "minutes"], ["hours", hours && value === 1 ? "hour" : "hours"]]}
        onChange={(next) => {
          setUnit(next);
          if (next === "hours" && minutes % 60) onChange(clamp(Math.round(minutes / 60), 24) * 60);
        }}
      />
    </div>
  );
}
