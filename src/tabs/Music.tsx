import { Music2, Pause, Play, SkipBack, SkipForward } from "lucide-react";
import { useEffect, useState } from "react";
import { api, type Media } from "../lib/api";
import { useNow } from "../lib/hooks";
import { Empty, IconButton, Slider, useNotch } from "../lib/ui";

function clock(ms: number) {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const rest = String(seconds % 60).padStart(2, "0");
  return hours ? `${hours}:${String(minutes).padStart(2, "0")}:${rest}` : `${minutes}:${rest}`;
}

export function Music({ media }: { media: Media | null }) {
  const { attempt } = useNotch();
  const now = useNow(500, media?.playing);
  const [seeking, setSeeking] = useState<number | null>(null);

  // Keep showing the chosen position until the player reports a new one.
  useEffect(() => setSeeking(null), [media?.positionMs, media?.measuredAt, media?.title]);

  if (!media) {
    return (
      <Empty icon={Music2} title="Nothing playing">
        Start music or a video in any app and it shows up here.
      </Empty>
    );
  }

  const elapsed = media.playing ? Math.max(0, now - media.measuredAt) : 0;
  const position = seeking ?? Math.min(media.positionMs + elapsed, media.durationMs);

  return (
    <div className="music">
      <div className={`artwork ${media.playing ? "" : "paused"}`}>
        {media.artwork ? <img src={media.artwork} alt="" draggable={false} /> : <Music2 size={44} strokeWidth={1.25} />}
      </div>
      <div className="track">
        <h1 data-name={media.title}>{media.title || "Unknown title"}</h1>
        <p data-name={media.artist}>{media.artist || media.album}</p>
        {media.durationMs > 0 && (
          <div className="timeline">
            <Slider
              label="Position"
              value={position}
              max={media.durationMs}
              disabled={!media.canSeek}
              onChange={setSeeking}
              onCommit={(ms) => {
                if (seeking === null) return;
                void attempt(api.mediaAction({ type: "seek", ms })).then((ok) => ok || setSeeking(null));
              }}
            />
            <span>{clock(position)}</span>
            <span>{clock(media.durationMs)}</span>
          </div>
        )}
        <div className="transport">
          <IconButton
            icon={SkipBack}
            label="Previous"
            size={20}
            disabled={!media.canPrevious}
            onClick={() => void attempt(api.mediaAction({ type: "previous" }))}
          />
          <IconButton
            icon={media.playing ? Pause : Play}
            label={media.playing ? "Pause" : "Play"}
            size={24}
            className="primary"
            onClick={() => void attempt(api.mediaAction({ type: "toggle" }))}
          />
          <IconButton
            icon={SkipForward}
            label="Next"
            size={20}
            disabled={!media.canNext}
            onClick={() => void attempt(api.mediaAction({ type: "next" }))}
          />
        </div>
      </div>
    </div>
  );
}
