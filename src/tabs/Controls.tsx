import {
  Bluetooth, Camera, Folder, Gauge, Lock, type LucideIcon, Mic, MicOff, Moon, MoonStar, Power, RotateCcw,
  Settings, Sun, SunMoon, Target, Volume2, VolumeX, Wifi,
} from "lucide-react";
import { useEffect, useState } from "react";
import { api, type Controls as State, type PowerAction } from "../lib/api";
import { useLoad, useThrottled } from "../lib/hooks";
import { Blocks, IconButton, LevelSlider, useNotch, useTabLoad, Waiting } from "../lib/ui";

const TOOLS: { id: string; label: string; icon: LucideIcon }[] = [
  { id: "snip", label: "Screenshot", icon: Camera },
  { id: "nightlight", label: "Night light", icon: MoonStar },
  { id: "focus", label: "Focus", icon: Target },
  { id: "taskmanager", label: "Task Manager", icon: Gauge },
  { id: "explorer", label: "File Explorer", icon: Folder },
  { id: "settings", label: "Settings", icon: Settings },
];

const POWER: { id: PowerAction; label: string; icon: LucideIcon; confirm?: boolean }[] = [
  { id: "lock", label: "Lock", icon: Lock },
  { id: "sleep", label: "Sleep", icon: Moon },
  { id: "restart", label: "Restart", icon: RotateCcw, confirm: true },
  { id: "shutdown", label: "Shut down", icon: Power, confirm: true },
];

function Toggle(props: { icon: LucideIcon; label: string; on: boolean; detail?: string; onClick: () => Promise<void>; onMore?: () => void }) {
  const Icon = props.icon;
  const [busy, setBusy] = useState(false);
  return (
    <button
      type="button"
      className="toggle"
      aria-pressed={props.on}
      aria-busy={busy}
      title={props.onMore ? `${props.label} (right-click for settings)` : props.label}
      onClick={async () => {
        // Radios can take a moment, and a second click would undo the first.
        if (busy) return;
        setBusy(true);
        await props.onClick();
        setBusy(false);
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        props.onMore?.();
      }}
    >
      <span className={`disc ${busy ? "busy" : ""}`}><Icon size={18} /></span>
      <span className="toggle-name">
        {props.label}
        <small>{props.detail ?? (props.on ? "On" : "Off")}</small>
      </span>
    </button>
  );
}

export function Controls() {
  const { attempt, notify, close } = useNotch();
  const { value: state, setValue, refresh, error, retry } = useTabLoad(api.getControls, 3000);
  const { value: brightness, setValue: setBrightness } = useLoad(api.getBrightness, notify);
  const [confirming, setConfirming] = useState<PowerAction | null>(null);

  const sendVolume = useThrottled(async (volume: number) => void (await attempt(api.setOutput({ volume }))), 30);
  const sendBrightness = useThrottled(async (percent: number) => void (await attempt(api.setBrightness(percent))), 120);

  useEffect(() => {
    if (!confirming) return;
    const timer = setTimeout(() => setConfirming(null), 4000);
    return () => clearTimeout(timer);
  }, [confirming]);

  if (!state) {
    return (
      <Waiting what="the controls" error={error} retry={() => void retry()}>
        <Blocks className="toggles" count={4} />
        <Blocks className="level-blocks" count={2} />
      </Waiting>
    );
  }

  /** Shows the change at once, then reads back what Windows did. */
  const change = async (next: Partial<State>, action: Promise<void>) => {
    setValue({ ...state, ...next });
    await attempt(action);
    await refresh();
  };
  const tool = async (id: string) => {
    await close();
    await attempt(api.openTool(id));
  };
  const { wifi, bluetooth, darkMode, microphoneMuted, output } = state;

  return (
    <div className="controls">
      <div className="toggles">
        {wifi !== null && (
          <Toggle
            icon={Wifi} label="Wi-Fi" on={wifi} onMore={() => void tool("wifi")}
            onClick={() => change({ wifi: !wifi }, api.setRadio("wifi", !wifi))}
          />
        )}
        {bluetooth !== null && (
          <Toggle
            icon={Bluetooth} label="Bluetooth" on={bluetooth} onMore={() => void tool("bluetooth")}
            onClick={() => change({ bluetooth: !bluetooth }, api.setRadio("bluetooth", !bluetooth))}
          />
        )}
        {microphoneMuted !== null && (
          <Toggle
            icon={microphoneMuted ? MicOff : Mic} label="Microphone" on={!microphoneMuted}
            detail={microphoneMuted ? "Muted" : "On"} onMore={() => void tool("sound")}
            onClick={() => change({ microphoneMuted: !microphoneMuted }, api.setMicrophoneMuted(!microphoneMuted))}
          />
        )}
        <Toggle
          icon={SunMoon} label="Dark mode" on={darkMode}
          onClick={() => change({ darkMode: !darkMode }, api.setDarkMode(!darkMode))}
        />
      </div>

      <div className="levels">
        {output && (
          <div className="level-row">
            <IconButton
              className={output.muted ? "round silenced" : "round"}
              icon={output.muted ? VolumeX : Volume2}
              label={output.muted ? "Unmute" : "Mute"}
              onClick={() => void change({ output: { ...output, muted: !output.muted } }, api.setOutput({ muted: !output.muted }))}
            />
            <LevelSlider
              label="Volume"
              muted={output.muted}
              value={Math.round(output.volume * 100)}
              onChange={(v) => {
                setValue({ ...state, output: { ...output, volume: v / 100 } });
                void sendVolume(v / 100);
              }}
            />
          </div>
        )}
        {brightness != null && (
          <div className="level-row">
            <IconButton className="round" icon={Sun} label="Display settings" onClick={() => void tool("display")} />
            <LevelSlider
              label="Brightness"
              value={brightness}
              onChange={(v) => {
                setBrightness(v);
                void sendBrightness(v);
              }}
            />
          </div>
        )}
      </div>

      <div className="shortcuts">
        {TOOLS.map(({ id, label, icon }) => (
          <IconButton key={id} icon={icon} label={label} onClick={() => void tool(id)} />
        ))}
        <span className="divider" />
        {POWER.map(({ id, label, icon, confirm }) =>
          confirming === id ? (
            <button key={id} type="button" className="confirm" onClick={() => void attempt(api.power(id))}>
              {label}?
            </button>
          ) : (
            <IconButton
              key={id}
              icon={icon}
              label={label}
              onClick={async () => {
                if (confirm) return setConfirming(id);
                await close();
                await attempt(api.power(id));
              }}
            />
          ),
        )}
      </div>
    </div>
  );
}
