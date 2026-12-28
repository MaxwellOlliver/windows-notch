import { AppWindow, SlidersHorizontal, Volume2, VolumeX } from "lucide-react";
import { useEffect, useRef } from "react";
import { api, type Level, type MixerEntry } from "../lib/api";
import { useThrottled } from "../lib/hooks";
import { Blocks, Empty, IconButton, LevelSlider, RemoteIcon, useNotch, useTabLoad, Waiting } from "../lib/ui";

function Row({ entry, onChange }: { entry: MixerEntry; onChange: (change: Partial<Level>) => void }) {
  const { attempt } = useNotch();
  const send = useThrottled(
    async (volume: number) => void (await attempt(api.setAppVolume(entry.id, { volume }))),
    30,
  );
  const percent = Math.round(entry.volume * 100);
  return (
    <li>
      <LevelSlider
        label={`${entry.name} volume`}
        name={entry.name}
        icon={entry.id === "system"
          ? <AppWindow size={20} strokeWidth={1.5} />
          : <RemoteIcon id={entry.id} load={() => api.appIcon(entry.id, true)} fallback={AppWindow} />}
        value={percent}
        muted={entry.muted}
        onChange={(v) => {
          onChange({ volume: v / 100 });
          void send(v / 100);
        }}
      />
      <IconButton
        className={entry.muted ? "round silenced" : "round"}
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
  const touched = useRef(0);
  const shown = useRef<MixerEntry[]>(undefined);
  const { value: entries, setValue, error, retry } = useTabLoad(
    async (): Promise<MixerEntry[]> => {
      const next = await api.getMixer();
      // Do not fight a slider the user is moving right now.
      return Date.now() - touched.current < 600 && shown.current ? shown.current : next;
    },
    1000,
  );
  useEffect(() => {
    shown.current = entries;
  });

  if (!entries) {
    return <Waiting what="the volume mixer" error={error} retry={() => void retry()}><Blocks className="level-blocks" count={4} /></Waiting>;
  }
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
