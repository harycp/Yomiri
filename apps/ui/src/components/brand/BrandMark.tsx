import antMarkDark from "../../assets/brand/ant-mark-dark.svg";
import antMarkLight from "../../assets/brand/ant-mark-light.svg";
import antMarkSmallDark from "../../assets/brand/ant-mark-small-dark.svg";
import antMarkSmallLight from "../../assets/brand/ant-mark-small-light.svg";
import type { AppTheme } from "../../lib/tauri";

interface BrandMarkProps {
  /** Active workspace theme; Obsidian Dark uses ivory mark, Paper/Sepia use dark charcoal mark. */
  theme?: AppTheme | "light" | "dark";
  /** Rendered square size in CSS pixels. Sizes <= 20 automatically use the 16x16 small-optimized mark. */
  size?: number;
  className?: string;
}

/**
 * Official haread Pixel Ant brand mark with automatic Light/Dark & Small/Full variant switching.
 */
export function BrandMark({
  theme = "obsidian_dark",
  size = 24,
  className = "",
}: BrandMarkProps) {
  const isDark = theme === "obsidian_dark" || theme === "dark";
  const isSmall = size <= 20;
  const src = isDark
    ? isSmall
      ? antMarkSmallDark
      : antMarkDark
    : isSmall
      ? antMarkSmallLight
      : antMarkLight;

  return (
    <img
      src={src}
      alt=""
      aria-hidden="true"
      width={size}
      height={size}
      draggable={false}
      className={`shrink-0 select-none ${className}`}
      style={{
        width: size,
        height: size,
        imageRendering: "pixelated",
      }}
    />
  );
}
