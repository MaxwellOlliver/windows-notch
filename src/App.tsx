import { getCurrentWebview } from "@tauri-apps/api/webview";
import { BatteryCharging, BatteryMedium, Check, Droplet, Settings as SettingsIcon } from "lucide-react";
import { type CSSProperties, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, type Media, type Settings, type TabId, type WaterAction, type WaterState } from "./lib/api";
import { duration, useLoad, useSaveSettings, useTauriEvent, useTime } from "./lib/hooks";
import { IconButton, Mark, Message, type Notice, NotchContext } from "./lib/ui";
import { Apps } from "./tabs/Apps";
import { Clipboard } from "./tabs/Clipboard";
import { Controls } from "./tabs/Controls";
import { Discord } from "./tabs/Discord";
import { Glass } from "./tabs/Glass";
import { Mixer } from "./tabs/Mixer";
import { Music } from "./tabs/Music";
import { Shelf } from "./tabs/Shelf";
import { TABS } from "./tabs/tabs";
import { Water } from "./tabs/Water";

// Logical pixels. The open size must fit the window made in src-tauri/src/notch.rs.
const CLOSED = { width: 126, height: 36 };
const CLOSED_PLAYING = { width: 250, height: 36 };
const CLOSED_WATER = { width: 200, height: 36 };
/** Between closed and open: a card with one thing that needs attention. */
const CARD_WATER = { width: 370, height: 76 };
const CARD_MESSAGE = { width: 370, height: 64 };
const OPEN = { width: 640, height: 300 };
/** The open notch grows by this much to show a message, so it never covers a button. */
const MESSAGE_HEIGHT = 54;
/** Space between the top of the screen and the pill. */
const GAP = 8;
const CLOSE_DELAY = 300;
/** How long a reminder stays a card without any interaction before it shrinks to the pill. */
const CARD_TIME = 60_000;
/** A click this soon after the card came up was meant for the pill. */
const CARD_SETTLE = 500;

export function App() {
  const [settings, setSettings] = useState<Settings>();
  const [media, setMedia] = useState<Media | null>(null);
  const [water, setWater] = useState<WaterState>({ dueAt: null, waiting: false });
  const [open, setOpen] = useState(false);
  /** The card of a waiting reminder is showing. */
  const [expanded, setExpanded] = useState(false);
  const expandedAt = useRef(0);
  const mouseInside = useRef(false);
  /** A reminder came while the notch was open, so its card has not been shown yet. */
  const unseen = useRef(false);
  const [view, setView] = useState<TabId>("music");
  const [message, setMessage] = useState<Notice | null>(null);
  const [dropping, setDropping] = useState(false);
  const [shelfVersion, setShelfVersion] = useState(0);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  /** The notch has the keyboard, so leaving with the mouse must not close it. */
  const held = useRef(false);
  /** The tab to go back to after a water reminder brought up its own. */
  const interrupted = useRef<TabId | null>(null);

  const notify = useCallback((text: unknown, kind: Notice["kind"] = "error") => setMessage({ text: String(text), kind }), []);
  const clearMessage = useCallback(() => setMessage(null), []);
  const shrinkLater = useCallback(() => {
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setExpanded(false), CARD_TIME);
  }, []);
  const expand = useCallback(() => {
    expandedAt.current = Date.now();
    unseen.current = false;
    setExpanded(true);
    // With the mouse on it, the wait starts when the mouse leaves.
    if (!mouseInside.current) shrinkLater();
  }, [shrinkLater]);
  const close = useCallback(async () => {
    clearTimeout(timer.current);
    setOpen(false);
    if (unseen.current) expand();
    else setExpanded(false);
    if (interrupted.current) setView(interrupted.current);
    interrupted.current = null;
    setMessage(null);
    held.current = false;
    await api.releaseFocus().catch(() => {}); // The notch is already closed, so nothing is lost.
  }, [expand]);
  const reveal = useCallback(() => {
    if (water.waiting) {
      interrupted.current ??= view;
      setView("water");
    }
    setOpen(true);
  }, [water.waiting, view]);
  const show = useCallback(() => {
    clearTimeout(timer.current);
    if (!open) reveal();
    void api.takeFocus();
  }, [open, reveal]);
  const context = useMemo(
    () => ({
      notify,
      close,
      attempt: async (action: Promise<unknown>) => {
        try {
          await action;
          // Whatever went wrong before, it works now.
          setMessage((shown) => (shown?.kind === "error" ? null : shown));
          return true;
        } catch (error) {
          notify(error);
          return false;
        }
      },
    }),
    [notify, close],
  );

  useEffect(() => {
    api.getSettings().then((loaded) => {
      setSettings(loaded);
      setView(loaded.tabs.find((tab) => tab.visible)!.id);
    }, (error) => notify(error));
    api.getMedia().then(setMedia, (error) => notify(error));
    api.getWater().then(setWater, (error) => notify(error));
  }, [notify]);

  useTauriEvent<Media | null>("media", setMedia);
  useTauriEvent<Settings>("settings", setSettings);
  useTauriEvent<WaterState>("water", (next) => {
    setWater(next);
    if (!next.waiting) {
      unseen.current = false;
      setExpanded(false);
    } else if (!water.waiting) {
      if (open) unseen.current = true;
      else {
        clearTimeout(timer.current);
        expand();
      }
    }
  });
  const save = useSaveSettings(settings, setSettings);
  useTauriEvent("open", show);
  useTauriEvent("toggle", () => (open ? void close() : show()));
  useTauriEvent<boolean>("notch-hover", (inside) => {
    mouseInside.current = inside;
    clearTimeout(timer.current);
    if (inside && !open && !expanded && !message && settings?.openOn === "hover") {
      timer.current = setTimeout(water.waiting ? expand : reveal, settings.hoverDelayMs);
    } else if (!inside && open && !held.current) {
      timer.current = setTimeout(close, CLOSE_DELAY);
    } else if (!inside && expanded) {
      shrinkLater();
    }
  });

  useTauriEvent<boolean>("notch-focus", (focused) => {
    if (focused) {
      held.current = true;
      clearTimeout(timer.current);
    } else if (held.current) {
      void close();
    }
  });

  useEffect(() => {
    const stop = getCurrentWebview().onDragDropEvent(({ payload }) => {
      setDropping(payload.type === "enter" || payload.type === "over");
      if (payload.type === "enter") {
        clearTimeout(timer.current);
        interrupted.current = null;
        setView("shelf");
        setOpen(true);
      }
      if (payload.type === "leave" && !held.current) {
        clearTimeout(timer.current);
        timer.current = setTimeout(close, CLOSE_DELAY);
      }
      if (payload.type === "drop" && payload.paths.length) {
        void context.attempt(api.addToShelf(payload.paths)).then(() => setShelfVersion((v) => v + 1));
      }
    });
    return () => void stop.then((unlisten) => unlisten());
  }, [context, close]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") void close();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [close]);

  const size = open
    ? { width: OPEN.width, height: OPEN.height + (message ? MESSAGE_HEIGHT : 0) }
    : message ? CARD_MESSAGE : water.waiting ? (expanded ? CARD_WATER : CLOSED_WATER) : media?.playing ? CLOSED_PLAYING : CLOSED;
  const ready = settings !== undefined;
  useEffect(() => {
    // The gap counts as part of the notch, so pushing the mouse against the screen edge opens it.
    if (ready) void api.setNotchSize(size.width, size.height + GAP);
  }, [ready, size.width, size.height]);

  const openSettings = async () => {
    // On failure the notch stays open to show the error.
    if (await context.attempt(api.openSettings())) await close();
  };

  if (!settings) return null;

  const onClick = () => {
    clearTimeout(timer.current);
    if (water.waiting && !expanded && !message) expand();
    else if (!expanded || Date.now() - expandedAt.current > CARD_SETTLE) reveal();
  };
  const visible = settings.tabs.filter((tab) => tab.visible).map((tab) => tab.id);
  // Dropped files open the shelf, and a reminder opens the water tab, even when they are hidden.
  const current = view === "shelf" || view === "water" || visible.includes(view) ? view : visible[0];

  return (
    <NotchContext value={context}>
      <main
        className={`notch ${open ? "open" : message || (water.waiting && expanded) ? "card" : "closed"}`}
        style={{ width: size.width, height: size.height, "--gap": `${GAP}px`, "--accent": settings.accent } as CSSProperties}
        onClick={open ? undefined : onClick}
        onContextMenu={(e) => e.preventDefault()}
      >
        {open ? (
          <div className="content">
            <nav>
              {visible.includes(current) && <Mark index={visible.indexOf(current)} />}
              {visible.map((id) => (
                <IconButton
                  key={id} icon={TABS[id].icon} label={TABS[id].label} active={current === id}
                  className={id === "water" && water.waiting ? "due" : ""}
                  onClick={() => {
                    interrupted.current = null;
                    setView(id);
                    clearMessage();
                  }}
                />
              ))}
              <Status clock24h={settings.clock24h} />
              <IconButton icon={SettingsIcon} label="Settings" onClick={() => void openSettings()} />
            </nav>
            <section className="panel" key={current}>
              {current === "music" && <Music media={media} />}
              {current === "controls" && <Controls />}
              {current === "mixer" && <Mixer />}
              {current === "clipboard" && <Clipboard enabled={settings.clipboardEnabled} />}
              {current === "shelf" && <Shelf version={shelfVersion} dropping={dropping} />}
              {current === "apps" && <Apps />}
              {current === "discord" && <Discord />}
              {current === "water" && <Water water={water} settings={settings} save={(change) => void context.attempt(save(change))} />}
            </section>
            {message && <Message notice={message} onDone={clearMessage} />}
          </div>
        ) : message ? (
          // Something the notch closed for did not work, such as opening an app.
          <div className="card-content" style={{ width: CARD_MESSAGE.width }}><Message notice={message} onDone={clearMessage} /></div>
        ) : water.waiting && expanded ? (
          <Reminder minutes={settings.waterMinutes} act={(type) => void context.attempt(api.waterAction({ type }))} />
        ) : water.waiting ? (
          <div className="summary reminder"><Droplet size={16} fill="currentColor" /> <span role="status">Time to drink water</span></div>
        ) : (
          <Closed media={media} clock24h={settings.clock24h} />
        )}
      </main>
    </NotchContext>
  );
}

function Reminder({ minutes, act }: { minutes: number; act: (type: WaterAction["type"]) => void }) {
  return (
    <div className="card-content" style={{ width: CARD_WATER.width }}>
      <Glass level={0} />
      <div className="card-text">
        <strong role="status">Time to drink water</strong>
        <span>Every {duration(minutes * 60_000)}</span>
      </div>
      {/* A click beside the buttons opens the notch, and one on them must not. */}
      <div className="card-actions" onClick={(e) => e.stopPropagation()}>
        <button type="button" className="later" onClick={() => act("later")}>In 10 min</button>
        <button type="button" className="done" aria-label="I drank water" data-tip="I drank water" onClick={() => act("drank")}>
          <Check size={20} strokeWidth={2.5} />
        </button>
      </div>
    </div>
  );
}

function Closed({ media, clock24h }: { media: Media | null; clock24h: boolean }) {
  const time = useTime(clock24h);
  if (!media?.playing) return <div className="summary idle">{time}</div>;
  return (
    <div className="summary">
      {media.artwork ? <img src={media.artwork} alt="" draggable={false} /> : <span className="dot" />}
      <span className="title">{media.title}</span>
      <Bars />
    </div>
  );
}

/** How many readings each bar lags behind, so sound ripples out from the middle. */
const BAR_DELAYS = [2, 0, 1, 3];

/** Follows the live sound level, sent by src-tauri/src/audio.rs. */
function Bars() {
  const [levels, setLevels] = useState([0, 0, 0, 0]);
  useTauriEvent<number>("level", (level) => setLevels((recent) => [level, ...recent.slice(0, 3)]));
  return (
    <span className="bars" aria-hidden>
      {BAR_DELAYS.map((delay) => <i key={delay} style={{ "--level": levels[delay] } as CSSProperties} />)}
    </span>
  );
}

function Status({ clock24h }: { clock24h: boolean }) {
  const time = useTime(clock24h);
  // Desktops have no battery, and a failed reading is not worth a message.
  const { value: battery } = useLoad(api.getBattery, () => {}, 30_000);
  return (
    <div className="status">
      {battery && (
        <span>
          {battery.charging ? <BatteryCharging size={16} /> : <BatteryMedium size={16} />}
          {battery.percent}%
        </span>
      )}
      <time>{time}</time>
    </div>
  );
}
