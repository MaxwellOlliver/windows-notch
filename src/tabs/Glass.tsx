const OUTLINE = "M18 0H122Q142 0 139 20L125 148Q122 172 98 172H42Q18 172 15 148L1 20Q-2 0 18 0Z";
/** Repeats every 80 units, so sliding it by 80 loops without a jump. */
const WAVE = "M-80 0q20 -6 40 0t40 0t40 0t40 0t40 0t40 0t40 0t40 0V180H-80Z";
const FULL = 30;
const EMPTY = 152;

/** A glass of water. `level` goes from 0, with a last sip at the bottom, to 1. */
export function Glass({ level }: { level: number }) {
  return (
    <svg className="glass" viewBox="0 0 140 172" aria-hidden="true">
      <clipPath id="glass-inside"><path d={OUTLINE} /></clipPath>
      <g clipPath="url(#glass-inside)">
        <path className="glass-body" d={OUTLINE} />
        <g className="glass-level" style={{ transform: `translateY(${EMPTY + (FULL - EMPTY) * level}px)` }}>
          <path className="wave back" d={WAVE} />
          <path className="wave" d={WAVE} />
        </g>
      </g>
    </svg>
  );
}
