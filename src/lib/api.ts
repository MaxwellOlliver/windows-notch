import { invoke } from "@tauri-apps/api/core";

// These types mirror the structs in src-tauri/src.

export type TabId = "music" | "controls" | "mixer" | "clipboard" | "shelf" | "apps" | "discord" | "water";

export interface Settings {
  openOn: "hover" | "click";
  hoverDelayMs: number;
  monitor: string | null;
  hideInFullscreen: boolean;
  startWithWindows: boolean;
  shortcut: string;
  clock24h: boolean;
  accent: string;
  clipboardEnabled: boolean;
  clipboardLimit: number;
  waterReminder: boolean;
  waterMinutes: number;
  tabs: { id: TabId; visible: boolean }[];
}

export interface Media {
  appId: string;
  title: string;
  artist: string;
  album: string;
  artwork: string | null;
  playing: boolean;
  canSeek: boolean;
  canNext: boolean;
  canPrevious: boolean;
  positionMs: number;
  measuredAt: number;
  durationMs: number;
}

export interface Level {
  volume: number;
  muted: boolean;
}

export interface MixerEntry extends Level {
  id: string;
  name: string;
}

export interface Controls {
  wifi: boolean | null;
  bluetooth: boolean | null;
  darkMode: boolean;
  microphoneMuted: boolean | null;
  output: Level | null;
}

export interface Battery {
  percent: number;
  charging: boolean;
}

export interface Clip {
  id: number;
  kind: "text" | "image";
  preview: string;
  length: number;
  pinned: boolean;
  usedAt: number;
}

export interface ShelfItem {
  path: string;
  name: string;
  folder: boolean;
  missing: boolean;
}

export interface App {
  id: string;
  name: string;
}

export interface Pin extends App {
  kind: "app" | "path";
}

export interface MonitorInfo {
  name: string;
  label: string;
  primary: boolean;
}

export type MediaAction =
  | { type: "toggle" }
  | { type: "next" }
  | { type: "previous" }
  | { type: "seek"; ms: number };

export interface DiscordUser {
  id: string;
  name: string;
  avatar: string;
  muted: boolean;
  deafened: boolean;
  speaking: boolean;
}

export interface DiscordState {
  status: "off" | "closed" | "signedOut" | "signingIn" | "ready";
  error: string | null;
  call: { name: string; server: { name: string; icon: string | null } | null; users: DiscordUser[] } | null;
  muted: boolean;
  deafened: boolean;
}

export type DiscordAction =
  | { type: "signIn" }
  | { type: "voice"; muted?: boolean; deafened?: boolean }
  | { type: "leave" };

export interface WaterState {
  /** When the next reminder comes. */
  dueAt: number | null;
  /** A reminder is showing and waits for an answer. */
  waiting: boolean;
}

export type WaterAction = { type: "drank" } | { type: "later" };

export type PowerAction = "lock" | "sleep" | "restart" | "shutdown";

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  openSettings: () => invoke<void>("open_settings"),
  setNotchSize: (width: number, height: number) =>
    invoke<void>("set_notch_size", { size: { width, height } }),
  setDraggingOut: (active: boolean) => invoke<void>("set_dragging_out", { active }),
  takeFocus: () => invoke<void>("take_focus"),
  releaseFocus: () => invoke<void>("release_focus"),
  listMonitors: () => invoke<MonitorInfo[]>("list_monitors"),

  getMedia: () => invoke<Media | null>("get_media"),
  mediaAction: (action: MediaAction) => invoke<void>("media_action", { action }),

  getMixer: () => invoke<MixerEntry[]>("get_mixer"),
  setAppVolume: (id: string, change: Partial<Level>) =>
    invoke<void>("set_app_volume", { id, ...change }),
  setOutput: (change: Partial<Level>) => invoke<void>("set_output", { ...change }),
  setMicrophoneMuted: (muted: boolean) => invoke<void>("set_microphone_muted", { muted }),

  getControls: () => invoke<Controls>("get_controls"),
  setRadio: (radio: "wifi" | "bluetooth", on: boolean) => invoke<void>("set_radio", { radio, on }),
  setDarkMode: (on: boolean) => invoke<void>("set_dark_mode", { on }),
  getBrightness: () => invoke<number | null>("get_brightness"),
  setBrightness: (percent: number) => invoke<void>("set_brightness", { percent }),
  getBattery: () => invoke<Battery | null>("get_battery"),
  power: (action: PowerAction) => invoke<void>("power", { action }),
  openTool: (tool: string) => invoke<void>("open_tool", { tool }),

  getDiscord: () => invoke<DiscordState>("get_discord"),
  discordAction: (action: DiscordAction) => invoke<void>("discord_action", { action }),

  getWater: () => invoke<WaterState>("get_water"),
  waterAction: (action: WaterAction) => invoke<void>("water_action", { action }),

  listClips: () => invoke<Clip[]>("list_clips"),
  copyClip: (id: number) => invoke<void>("copy_clip", { id }),
  pinClip: (id: number, pinned: boolean) => invoke<void>("pin_clip", { id, pinned }),
  deleteClip: (id: number) => invoke<void>("delete_clip", { id }),
  clearClips: () => invoke<void>("clear_clips"),

  listShelf: () => invoke<ShelfItem[]>("list_shelf"),
  addToShelf: (paths: string[]) => invoke<void>("add_to_shelf", { paths }),
  removeFromShelf: (path: string) => invoke<void>("remove_from_shelf", { path }),
  clearShelf: () => invoke<void>("clear_shelf"),
  openPath: (path: string) => invoke<void>("open_path", { path }),
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),
  fileIcon: (path: string) => invoke<string>("file_icon", { path }),

  listApps: () => invoke<App[]>("list_apps"),
  appIcon: (id: string, path: boolean) => invoke<string>("app_icon", { id, path }),
  launch: (id: string, kind: Pin["kind"]) => invoke<void>("launch", { id, kind }),
  listPins: () => invoke<Pin[]>("list_pins"),
  pinApp: (app: App) => invoke<void>("pin_app", { id: app.id, name: app.name }),
  pinPath: (path: string) => invoke<void>("pin_path", { path }),
  unpin: (id: string) => invoke<void>("unpin", { id }),
};
