interface EmptyCoverProps {
  title: string;
  author: string;
  format: string;
  compact?: boolean;
}

const COVER_TONES: { bg: string; fg: string; rule: string }[] = [
  { bg: "#6d5443", fg: "#f4ebdf", rule: "rgba(244,235,223,0.35)" },
  { bg: "#444f40", fg: "#eef1e6", rule: "rgba(238,241,230,0.32)" },
  { bg: "#4f4352", fg: "#f1e9f2", rule: "rgba(241,233,242,0.32)" },
  { bg: "#2e2e32", fg: "#ebebed", rule: "rgba(235,235,237,0.28)" },
  { bg: "#8b7050", fg: "#fbf4e8", rule: "rgba(251,244,232,0.4)" },
  { bg: "#7b4540", fg: "#f8ebe8", rule: "rgba(248,235,232,0.35)" },
  { bg: "#d8cfbd", fg: "#2c261f", rule: "rgba(44,38,31,0.3)" },
  { bg: "#c4bdb0", fg: "#26231f", rule: "rgba(38,35,31,0.28)" },
];

function hashString(input: string): number {
  let h = 2166136261;
  for (let i = 0; i < input.length; i++) {
    h ^= input.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

/** Editorial typographic cover used when a book has no embedded cover image. */
export function EmptyCover({
  title,
  author,
  format,
  compact,
}: EmptyCoverProps) {
  const tone = COVER_TONES[hashString(title || format) % COVER_TONES.length];
  return (
    <div
      className="flex h-full w-full flex-col items-center justify-between px-[11%] py-[12%] text-center"
      style={{ backgroundColor: tone.bg, color: tone.fg }}
    >
      <div className="h-px w-8" style={{ backgroundColor: tone.rule }} />
      <div className="flex min-h-0 flex-col items-center gap-2.5">
        <div
          className={
            compact
              ? "line-clamp-3 text-[10px] leading-tight font-semibold break-words"
              : "line-clamp-5 text-[15px] leading-tight font-semibold break-words"
          }
          style={{ fontFamily: "Georgia, 'Times New Roman', serif" }}
        >
          {title}
        </div>
        {author && (
          <>
            <div className="h-px w-6" style={{ backgroundColor: tone.rule }} />
            <div className="line-clamp-2 text-[10.5px] tracking-wide uppercase opacity-80">
              {author}
            </div>
          </>
        )}
      </div>
      <div className="text-[9px] tracking-[0.2em] uppercase opacity-55">
        {format}
      </div>
    </div>
  );
}
