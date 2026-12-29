import { Check, ClipboardList, Pin, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type Clip } from "../lib/api";
import { useTauriEvent } from "../lib/hooks";
import { Blocks, Empty, IconButton, SearchField, useNotch, useTabLoad, Waiting } from "../lib/ui";

function ago(time: number) {
  const minutes = Math.floor((Date.now() - time) / 60_000);
  if (minutes < 1) return "now";
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? `${hours} h` : `${Math.floor(hours / 24)} d`;
}

export function Clipboard({ enabled }: { enabled: boolean }) {
  const { attempt, close } = useNotch();
  const { value: clips, refresh, error, retry } = useTabLoad(api.listClips);
  const [query, setQuery] = useState("");
  const [copied, setCopied] = useState<number | null>(null);
  useTauriEvent("clipboard", () => void refresh());

  useEffect(() => {
    if (copied === null) return;
    const timer = setTimeout(() => setCopied(null), 1200);
    return () => clearTimeout(timer);
  }, [copied]);

  const openSettings = async () => {
    if (await attempt(api.openSettings())) await close();
  };
  if (!clips) {
    return (
      <Waiting what="the clipboard history" error={error} retry={() => void retry()}>
        <Blocks className="search-block" count={1} />
        <Blocks className="clips" count={6} />
      </Waiting>
    );
  }
  if (!clips.length) {
    return enabled ? (
      <Empty icon={ClipboardList} title="Nothing copied yet">Text and pictures you copy are kept here, encrypted.</Empty>
    ) : (
      <Empty
        icon={ClipboardList} title="Clipboard history is off"
        action={<button type="button" className="main-button" onClick={() => void openSettings()}>Open settings</button>}
      >
        Turn on “Save clipboard history” to keep what you copy.
      </Empty>
    );
  }

  const wanted = query.trim().toLowerCase();
  const shown = clips.filter((c) => !wanted || (c.kind === "text" && c.preview.toLowerCase().includes(wanted)));
  const copy = async (clip: Clip) => {
    if (await attempt(api.copyClip(clip.id))) setCopied(clip.id);
  };
  const change = async (action: Promise<void>) => {
    await attempt(action);
    await refresh();
  };

  return (
    <div className="with-bar">
      <div className="bar">
        <SearchField value={query} placeholder="Search copied text" onChange={setQuery} />
        <button type="button" className="text-button" onClick={() => void change(api.clearClips())}>
          <Trash2 size={14} /> Clear unpinned
        </button>
      </div>
      <ul className="clips">
        {shown.map((clip) => (
          <li key={clip.id} className={`${clip.pinned ? "pinned" : ""} ${copied === clip.id ? "copied" : ""}`}>
            <button type="button" className="clip" data-tip="Copy again" onClick={() => void copy(clip)}>
              {clip.kind === "image" ? <img src={clip.preview} alt="Copied picture" draggable={false} /> : <span>{clip.preview.trim()}</span>}
            </button>
            <footer>
              {copied === clip.id ? <em><Check size={12} /> Copied</em> : <small>{ago(clip.usedAt)}</small>}
              <IconButton
                icon={Pin} label={clip.pinned ? "Unpin" : "Pin"} size={13}
                onClick={() => void change(api.pinClip(clip.id, !clip.pinned))}
              />
              <IconButton icon={X} label="Delete" size={13} onClick={() => void change(api.deleteClip(clip.id))} />
            </footer>
          </li>
        ))}
        {!shown.length && <li className="no-match">No copied text matches “{query}”.</li>}
      </ul>
    </div>
  );
}
