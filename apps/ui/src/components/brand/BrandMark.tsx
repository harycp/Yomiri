import yomiriMarkDark from "../../assets/brand/yomiri-mark-dark.svg";
import yomiriMarkLight from "../../assets/brand/yomiri-mark-light.svg";
import type { AppTheme } from "../../lib/tauri";

interface BrandMarkProps {
  /** Active workspace theme; Obsidian Dark uses contoured dark-mode mark, Paper/Sepia use light mark. */
  theme?: AppTheme | "light" | "dark";
  /** Rendered square size in CSS pixels. */
  size?: number;
  className?: string;
}

/**
 * Official Yomiri brand mark with automatic Light/Dark theme switching.
 */
export function BrandMark({
  theme = "obsidian_dark",
  size = 24,
  className = "",
}: BrandMarkProps) {
  const isDark = theme === "obsidian_dark" || theme === "dark";
  const src = isDark ? yomiriMarkDark : yomiriMarkLight;

  return (
    <img
      src={src}
      alt=""
      aria-hidden="true"
      width={size}
      height={size}
      draggable={false}
      className={`shrink-0 select-none object-contain ${className}`}
      style={{
        width: size,
        height: size,
      }}
    />
  );
}
