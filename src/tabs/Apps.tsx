import { AppWindow, Pin as PinIcon, PinOff } from "lucide-react";
import { useState } from "react";
import { api, type Pin } from "../lib/api";
import { useLoad } from "../lib/hooks";
import { IconButton, RemoteIcon, SearchField, useNotch } from "../lib/ui";

const MAX_RESULTS = 60;

/** Names that start with the search come first, then words inside the name. */
function rank(name: string, query: string) {
  const lower = name.toLowerCase();
  if (lower.startsWith(query)) return 0;
  if (lower.includes(` ${query}`)) return 1;
  return lower.includes(query) ? 2 : 3;
}

export function Apps() {
  const { attempt, notify, close } = useNotch();
  const { value: apps } = useLoad(api.listApps, notify);
  const { value: pins, refresh } = useLoad(api.listPins, notify);
  const [query, setQuery] = useState("");
  if (!apps || !pins) return <p className="hint loading">Loading apps…</p>;

  const pinned = new Set(pins.map((p) => p.id));
  const all: Pin[] = [
    ...pins.filter((p) => p.kind === "path"),
    ...apps.map((app): Pin => ({ ...app, kind: "app" })),
  ];
  const wanted = query.trim().toLowerCase();
  const results = wanted
    ? all
        .map((item) => ({ item, score: rank(item.name, wanted) }))
        .filter(({ score }) => score < 3)
        .sort((a, b) => a.score - b.score)
        .map(({ item }) => item)
    : [...pins, ...all.filter((item) => !pinned.has(item.id))];

  const open = async (item: Pin) => {
    await close();
    await attempt(api.launch(item.id, item.kind));
  };
  const togglePin = async (item: Pin) => {
    await attempt(pinned.has(item.id) ? api.unpin(item.id) : api.pinApp(item));
    await refresh();
  };

  return (
    <form
      className="with-bar"
      onSubmit={(e) => {
        e.preventDefault();
        if (wanted && results[0]) void open(results[0]);
      }}
    >
      <div className="bar">
        <SearchField value={query} placeholder="Search apps" onChange={setQuery} />
      </div>
      <ul className="tiles">
        {results.slice(0, MAX_RESULTS).map((item, index) => {
          const isPinned = pinned.has(item.id);
          return (
            <li key={item.id} className={wanted && index === 0 ? "first" : undefined}>
              <button type="button" className="tile" title={item.name} onClick={() => void open(item)}>
                <RemoteIcon id={item.id} load={() => api.appIcon(item.id, item.kind === "path")} fallback={AppWindow} />
                <span>{item.name}</span>
              </button>
              <div className={`tile-actions ${isPinned ? "keep" : ""}`}>
                <IconButton icon={isPinned ? PinOff : PinIcon} label={isPinned ? "Unpin" : "Pin"} size={12} onClick={() => void togglePin(item)} />
              </div>
            </li>
          );
        })}
        {!results.length && <li className="no-match">No app matches “{query}”.</li>}
      </ul>
    </form>
  );
}
