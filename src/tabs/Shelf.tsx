import { startDrag } from "@crabnebula/tauri-plugin-drag";
import { File, FileX, Folder, FolderOpen, Inbox, Pin, Trash2, X } from "lucide-react";
import { useRef } from "react";
import { api, type ShelfItem } from "../lib/api";
import { Blocks, Empty, IconButton, RemoteIcon, useNotch, useTabLoad, Waiting } from "../lib/ui";

// The drag needs a picture next to the cursor. One clear pixel leaves only the Windows cursor.
const NO_IMAGE =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
const DRAG_DISTANCE = 6;

export function Shelf({ version, dropping }: { version: number; dropping: boolean }) {
  // A new version means files were dropped, so start over with fresh data.
  return <ShelfItems key={version} dropping={dropping} />;
}

function ShelfItems({ dropping }: { dropping: boolean }) {
  const { attempt, notify } = useNotch();
  const { value: items, refresh, error, retry } = useTabLoad(api.listShelf);
  const press = useRef<{ x: number; y: number } | null>(null);

  if (!items) {
    return <Waiting what="the shelf" error={error} retry={() => void retry()}><Blocks className="tiles" count={12} /></Waiting>;
  }
  if (!items.length || dropping) {
    return (
      <div className={`drop ${dropping ? "ready" : ""}`}>
        <Empty icon={Inbox} title={dropping ? "Drop to keep here" : "The shelf is empty"}>
          {dropping ? undefined : "Drag files onto the notch, then drag them out wherever you need them."}
        </Empty>
      </div>
    );
  }

  const change = async (action: Promise<void>) => {
    await attempt(action);
    await refresh();
  };
  const dragOut = async (item: ShelfItem) => {
    // The notch steps aside so the file can be dropped on what is behind it.
    await api.setDraggingOut(true);
    const done = () => void api.setDraggingOut(false);
    if (!(await attempt(startDrag({ item: [item.path], icon: NO_IMAGE }, done)))) done();
  };

  return (
    <div className="with-bar">
      <div className="bar">
        <span className="hint">Drag files in or out. The originals stay where they are.</span>
        <button type="button" className="text-button" onClick={() => void change(api.clearShelf())}>
          <Trash2 size={14} /> Clear shelf
        </button>
      </div>
      <ul className="tiles">
        {items.map((item) => (
          <li key={item.path} className={item.missing ? "missing" : undefined}>
            <button
              type="button"
              className="tile"
              data-tip={item.missing ? `${item.path} is no longer there` : item.path}
              onClick={() => void attempt(api.openPath(item.path))}
              onPointerDown={(e) => {
                press.current = e.button === 0 && !item.missing ? { x: e.clientX, y: e.clientY } : null;
              }}
              onPointerMove={(e) => {
                const start = press.current;
                if (!start || Math.hypot(e.clientX - start.x, e.clientY - start.y) < DRAG_DISTANCE) return;
                press.current = null;
                void dragOut(item);
              }}
              onPointerUp={() => {
                press.current = null;
              }}
            >
              {item.missing ? (
                <FileX size={24} strokeWidth={1.5} />
              ) : (
                <RemoteIcon id={item.path} load={() => api.fileIcon(item.path)} fallback={item.folder ? Folder : File} />
              )}
              <span>{item.name}</span>
            </button>
            <div className="tile-actions">
              {!item.missing && (
                <>
                  <IconButton icon={FolderOpen} label="Show in folder" size={12} onClick={() => void attempt(api.revealPath(item.path))} />
                  <IconButton
                    icon={Pin} label="Pin to launcher" size={12}
                    onClick={() => void attempt(api.pinPath(item.path)).then((ok) => ok && notify(`${item.name} is in the launcher`, "done"))}
                  />
                </>
              )}
              <IconButton icon={X} label="Remove from shelf" size={12} onClick={() => void change(api.removeFromShelf(item.path))} />
            </div>
          </li>
        ))}
      </ul>
    </div>
  );
}
