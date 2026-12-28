import { AppWindow, SlidersHorizontal, Volume2, VolumeX } from "lucide-react";
import { useEffect, useRef } from "react";
import { api, type Level, type MixerEntry } from "../lib/api";
import { useLoad, useThrottled } from "../lib/hooks";
import { Empty, IconButton, RemoteIcon, Slider, useNotch } from "../lib/ui";

function Row({ entry, onChange }: { entry: MixerEntry; onChange: (change: Partial<Level>) => void }) {
  const { attempt } = useNotch();
  const send = useThrottled(
    async (volume: number) => void (await attempt(api.setAppVolume(entry.id, { volume }))),
    30,
  );
  const percent = Math.round(entry.volume * 100);
  return (
    <li>
      <span className="row-icon">
        {entry.id === "system" ? (
          <AppWindow size={20} strokeWidth={1.5} />
        ) : (
          <RemoteIcon id={entry.id} load={() => api.appIcon(entry.id, true)} fallback={AppWindow} />
        )}
      </span>
      <span className="row-name" title={entry.name}>{entry.name}</span>
      <Slider
        label={`${entry.name} volume`}
        value={percent}
        onChange={(v) => {
          onChange({ volume: v / 100 });
          void send(v / 100);
        }}
      />
      <output>{percent}</output>
      <IconButton
        icon={entry.muted ? VolumeX : Volume2}
        label={entry.muted ? `Unmute ${entry.name}` : `Mute ${entry.name}`}
        onClick={() => {
          onChange({ muted: !entry.muted });
          void attempt(api.setAppVolume(entry.id, { muted: !entry.muted }));
        }}
      />
    </li>
  );
}

export function Mixer() {
  const { notify } = useNotch();
  const touched = useRef(0);
  const shown = useRef<MixerEntry[]>(undefined);
  const { value: entries, setValue } = useLoad(
    async (): Promise<MixerEntry[]> => {
      const next = await api.getMixer();
      // Do not fight a slider the user is moving right now.
      return Date.now() - touched.current < 600 && shown.current ? shown.current : next;
    },
    notify,
    1000,
  );
  useEffect(() => {
    shown.current = entries;
  });

  if (!entries) return null;
  if (!entries.length) {
    return <Empty icon={SlidersHorizontal} title="No apps are using sound">Apps appear here when they play something.</Empty>;
  }
  return (
    <ul className="mixer">
      {entries.map((entry) => (
        <Row
          key={entry.id}
          entry={entry}
          onChange={(change) => {
            touched.current = Date.now();
            setValue(entries.map((e) => (e.id === entry.id ? { ...e, ...change } : e)));
          }}
        />
      ))}
    </ul>
  );
}
