import { api, type Settings } from "./api";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";

/** Runs `handler` for each Tauri event, always with its latest closure. */
export function useTauriEvent<T>(name: string, handler: (payload: T) => void) {
  const latest = useRef(handler);
  useEffect(() => {
    latest.current = handler;
  });
  useEffect(() => {
    const stop = listen<T>(name, (event) => latest.current(event.payload));
    return () => void stop.then((unlisten) => unlisten());
  }, [name]);
}

/** Loads a value on mount, on `refresh`, and every `everyMs` while mounted. */
export function useLoad<T>(load: () => Promise<T>, onError: (error: unknown) => void, everyMs?: number) {
  const [value, setValue] = useState<T>();
  const [error, setError] = useState<string>();
  /** Keeps a repeating load from reporting the same trouble every time. */
  const failing = useRef(false);
  const latest = useRef({ load, onError });
  useEffect(() => {
    latest.current = { load, onError };
  });
  const run = useRef(0);

  const refresh = useCallback(async () => {
    const mine = ++run.current;
    try {
      const next = await latest.current.load();
      // A slower, older answer must not overwrite a newer one.
      if (mine !== run.current) return;
      failing.current = false;
      setError(undefined);
      setValue(next);
    } catch (reason) {
      if (mine !== run.current) return;
      setError(String(reason));
      if (!failing.current) latest.current.onError(reason);
      failing.current = true;
    }
  }, []);
  /** Forgets the last error, so the wait shows again. */
  const retry = useCallback(() => {
    setError(undefined);
    return refresh();
  }, [refresh]);

  useEffect(() => {
    void refresh();
    const timer = everyMs ? setInterval(refresh, everyMs) : undefined;
    return () => {
      clearInterval(timer);
      run.current++;
    };
  }, [refresh, everyMs]);

  return { value, setValue, error, refresh, retry };
}

/** Sends slider values at a steady pace and always sends the last one. */
export function useThrottled<T>(send: (value: T) => Promise<void>, everyMs: number) {
  const latest = useRef(send);
  useEffect(() => {
    latest.current = send;
  });
  const pending = useRef<{ value: T } | null>(null);
  const busy = useRef(false);

  return useCallback(
    async (value: T) => {
      pending.current = { value };
      if (busy.current) return;
      busy.current = true;
      while (pending.current) {
        const next = pending.current.value;
        pending.current = null;
        await latest.current(next);
        await new Promise((done) => setTimeout(done, everyMs));
      }
      busy.current = false;
    },
    [everyMs],
  );
}

/** The time of day, as the notch shows it. */
export function useTime(clock24h: boolean) {
  // Checking every few seconds keeps the minute change close to the system clock.
  const now = useNow(5000);
  return timeOfDay(now, clock24h);
}

/** "1 h 20 min", rounded up so it never says 0. */
export function duration(ms: number) {
  const minutes = Math.max(1, Math.ceil(ms / 60_000));
  const hours = Math.floor(minutes / 60);
  return [hours && `${hours} h`, minutes % 60 && `${minutes % 60} min`].filter(Boolean).join(" ");
}

export function timeOfDay(time: number, clock24h: boolean) {
  return new Date(time).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: !clock24h });
}

/**
 * Saves changes to the settings. Quick changes wait for each other, so none is saved over by an
 * older copy of the settings. Rejects when a change could not be saved.
 */
export function useSaveSettings(settings: Settings | undefined, onSaved: (settings: Settings) => void) {
  const latest = useRef(settings);
  useEffect(() => {
    latest.current = settings;
  }, [settings]);
  const saving = useRef<Promise<unknown>>(Promise.resolve());
  return useCallback(
    (change: Partial<Settings>) => {
      const result = saving.current.then(async () => {
        latest.current = await api.saveSettings({ ...latest.current!, ...change });
        onSaved(latest.current);
      });
      saving.current = result.catch(() => {}); // The caller handles it, and the next change goes on.
      return result;
    },
    [onSaved],
  );
}

export function useNow(everyMs: number, active = true) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), everyMs);
    return () => clearInterval(timer);
  }, [everyMs, active]);
  return now;
}
