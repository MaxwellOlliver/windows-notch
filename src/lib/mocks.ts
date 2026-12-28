import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { Clip, Controls, DiscordState, Media, MixerEntry, Pin, Settings, ShelfItem, WaterState } from "./api";

const cover =
  "data:image/svg+xml," +
  encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="200"><rect width="200" height="200" fill="#27406b"/><circle cx="130" cy="80" r="42" fill="#ffb86b"/><path d="M0 150 60 100l50 40 40-25 50 40v45H0z" fill="#13233f"/></svg>',
  );

/** Stands in for the Rust side, for working on the interface in a browser. */
export function installMocks() {
  let settings: Settings = {
    openOn: "hover", hoverDelayMs: 120, monitor: null, hideInFullscreen: true, startWithWindows: false,
    shortcut: "Ctrl+Alt+N", clock24h: true, accent: "#7cc4ff", clipboardEnabled: true, clipboardLimit: 100, waterReminder: false, waterMinutes: 60,
    tabs: (["music", "controls", "mixer", "clipboard", "shelf", "apps", "discord", "water"] as const).map((id) => ({ id, visible: true })),
  };
  const media: Media = {
    appId: "player", title: "Slow Morning Over the Bay", artist: "Sample Artist", album: "Sample Album", artwork: cover,
    playing: true, canSeek: true, canNext: true, canPrevious: false, positionMs: 83_000, measuredAt: Date.now(), durationMs: 214_000,
  };
  const controls: Controls = { wifi: true, bluetooth: false, darkMode: true, microphoneMuted: false, output: { volume: 0.62, muted: false } };
  const mixer: MixerEntry[] = [
    { id: "C:\\browser.exe", name: "Browser", volume: 1, muted: false },
    { id: "C:\\player.exe", name: "Music Player", volume: 0.45, muted: false },
    { id: "system", name: "System sounds", volume: 0.3, muted: true },
  ];
  let clips: Clip[] = [
    { id: 1, kind: "text", preview: "Rua das Flores, 120", length: 19, pinned: true, usedAt: Date.now() - 9e6 },
    { id: 2, kind: "text", preview: "cargo test --target x86_64-pc-windows-msvc", length: 42, pinned: false, usedAt: Date.now() },
    { id: 3, kind: "image", preview: cover, length: 900, pinned: false, usedAt: Date.now() - 3e5 },
    { id: 4, kind: "text", preview: "A longer piece of text that wraps over several lines, to check that the card cuts it off neatly instead of growing past its place in the list.", length: 140, pinned: false, usedAt: Date.now() - 4e6 },
  ];
  let shelf: ShelfItem[] = [
    { path: "C:\\Docs\\Invoice March.pdf", name: "Invoice March.pdf", folder: false, missing: false },
    { path: "C:\\Docs\\Photos", name: "Photos", folder: true, missing: false },
    { path: "C:\\Docs\\old draft with a long name.docx", name: "old draft with a long name.docx", folder: false, missing: true },
  ];
  const apps = ["Calculator", "Calendar", "Camera", "Clock", "File Explorer", "Mail", "Notepad", "Paint", "Photos", "Settings", "Terminal", "Visual Studio Code"].map((name) => ({ id: name, name }));
  let pins: Pin[] = [{ id: "Terminal", name: "Terminal", kind: "app" }];

  // The settings window is at http://localhost:1420/?settings.
  const page = new URLSearchParams(location.search);
  mockWindows(page.has("settings") ? "settings" : "notch");
  const discord: DiscordState = {
    status: "signedOut", error: null, muted: false, deafened: false,
    call: {
      name: "Lounge", server: { name: "Sample Server", icon: cover },
      users: ["Ana", "Bo", "Someone with a long name", "Cy", "Dee"].map((name, i) => ({
        id: String(i), name, avatar: cover, muted: i === 1, deafened: i === 3, speaking: false,
      })),
    },
  };
  const sendDiscord = () => void emit("discord", structuredClone(discord));
  setInterval(() => {
    if (discord.status !== "ready" || !discord.call) return;
    for (const user of discord.call.users) user.speaking = !user.muted && !user.deafened && Math.random() < 0.4;
    sendDiscord();
  }, 900);

  const water: WaterState = { dueAt: null, waiting: false };
  const nextGlass = (minutes: number) => {
    Object.assign(water, { dueAt: settings.waterReminder ? Date.now() + minutes * 60_000 : null, waiting: false });
    void emit("water", { ...water });
  };
  // ?thirsty brings up a reminder.
  if (page.has("thirsty")) {
    settings.waterReminder = true;
    water.waiting = true;
  }

  // ?slow keeps every tab loading for a while, ?broken fails their loading, ?refused fails every action.
  const reads = page.has("settings") ? /^(get|list)_/ : /^(get|list)_(?!settings|media|battery|water)/;
  const quiet = /^(get_|list_|take_focus|release_focus|set_notch_size|plugin:)/;

  mockIPC(
    async (command, payload) => {
      if (page.has("slow") && reads.test(command)) await new Promise((done) => setTimeout(done, 4000));
      if (page.has("broken") && reads.test(command)) throw "Windows did not answer in time";
      if (page.has("refused") && !quiet.test(command)) throw "Windows did not allow this. Check that the device is plugged in and try again.";
      const args = (payload ?? {}) as Record<string, any>;
      switch (command) {
        case "get_settings": return settings;
        case "save_settings": {
          const before = settings;
          settings = args.settings;
          if (before.waterReminder !== settings.waterReminder || before.waterMinutes !== settings.waterMinutes) nextGlass(settings.waterMinutes);
          return settings;
        }
        case "get_water": return { ...water };
        case "water_action": return nextGlass(args.action.type === "later" ? 10 : settings.waterMinutes);
        case "open_settings": return void window.open("/?settings");
        case "get_media": return media;
        case "media_action":
          if (args.action.type === "toggle") media.playing = !media.playing;
          if (args.action.type === "seek") media.positionMs = args.action.ms;
          media.measuredAt = Date.now();
          return void emit("media", { ...media });
        case "get_controls": return structuredClone(controls);
        case "set_output": return void Object.assign(controls.output!, args);
        case "set_radio": return void ((controls as any)[args.radio] = args.on);
        case "set_dark_mode": return void (controls.darkMode = args.on);
        case "set_microphone_muted": return void (controls.microphoneMuted = args.muted);
        case "get_brightness": return 70;
        case "get_battery": return { percent: 84, charging: true };
        case "get_mixer": return structuredClone(mixer);
        case "set_app_volume": {
          const { id, ...change } = args;
          return void Object.assign(mixer.find((entry) => entry.id === id)!, change);
        }
        case "get_discord": return structuredClone(discord);
        case "discord_action": {
          const { type, ...change } = args.action;
          if (type === "signIn") discord.status = "ready";
          if (type === "voice") Object.assign(discord, change);
          if (type === "leave") discord.call = null;
          return sendDiscord();
        }
        case "list_clips": return clips;
        case "pin_clip": return void (clips = clips.map((c) => (c.id === args.id ? { ...c, pinned: args.pinned } : c)));
        case "delete_clip": return void (clips = clips.filter((c) => c.id !== args.id));
        case "clear_clips": return void (clips = clips.filter((c) => c.pinned));
        case "list_shelf": return shelf;
        case "remove_from_shelf": return void (shelf = shelf.filter((s) => s.path !== args.path));
        case "clear_shelf": return void (shelf = []);
        case "list_apps": return apps;
        case "list_pins": return pins;
        case "pin_app": return void (pins = [...pins, { id: args.id, name: args.name, kind: "app" }]);
        case "unpin": return void (pins = pins.filter((p) => p.id !== args.id));
        case "list_monitors": return [{ name: "1", label: "Display 1 (2560 × 1440)", primary: true }, { name: "2", label: "Display 2 (1920 × 1080)", primary: false }];
        case "app_icon":
        case "file_icon": throw "No icon in the browser";
        default: return undefined;
      }
    },
    { shouldMockEvents: true },
  );

  // A beat twice a second.
  setInterval(() => {
    if (media.playing) void emit("level", Math.exp(-(Date.now() % 500) / 180) * (0.6 + Math.random() * 0.4));
  }, 50);

  // The Rust side watches the cursor. Here the page does.
  document.body.style.background = "linear-gradient(#5b7ba8, #b9c8d8)";
  let inside = false;
  window.addEventListener("mousemove", (e) => {
    const now = !!(e.target as Element).closest?.(".notch");
    if (now !== inside) void emit("notch-hover", (inside = now));
  });
}
