import { useEffect, useState } from "react";

const MOBILE_QUERY =
  "(max-width: 767px), (pointer: coarse) and (max-height: 500px)";

/**
 * Compact screens and phones rotated to landscape.
 * Used to switch drawers/bottom-sheets/navigation cleanly without breaking desktop layout.
 */
export function useIsMobile(): boolean {
  const [isMobile, setIsMobile] = useState<boolean>(() => {
    if (typeof window === "undefined") return false;
    return window.matchMedia(MOBILE_QUERY).matches;
  });

  useEffect(() => {
    if (typeof window === "undefined") return;
    const mq = window.matchMedia(MOBILE_QUERY);
    const update = () => setIsMobile(mq.matches);
    update();
    mq.addEventListener("change", update);
    return () => mq.removeEventListener("change", update);
  }, []);

  return isMobile;
}

export function isAndroidUserAgent(): boolean {
  if (typeof navigator === "undefined") return false;
  return /android/i.test(navigator.userAgent);
}
