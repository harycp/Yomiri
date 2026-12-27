import { useEffect, useRef, useState } from "react";
import { previewCover } from "../../lib/tauri";
import { EmptyCover } from "./EmptyCover";

// Share simultaneous requests without persisting provider URLs or image data.
const pending = new Map<string, Promise<string>>();

function loadCover(url: string) {
  const existing = pending.get(url);
  if (existing) return existing;
  const request = previewCover(url).finally(() => pending.delete(url));
  pending.set(url, request);
  return request;
}

export function CoverPreview({
  url,
  fallbackUrl,
  title,
}: {
  url?: string | null;
  fallbackUrl?: string | null;
  title: string;
}) {
  const frame = useRef<HTMLDivElement>(null);
  const [image, setImage] = useState("");

  useEffect(() => {
    const target = frame.current;
    setImage("");
    if (!target) return;
    let disposed = false;
    const sources = new Set([url, fallbackUrl]);
    async function load() {
      for (const source of sources) {
        if (disposed || !source?.startsWith("https://")) continue;
        try {
          const data = await loadCover(source);
          if (!disposed) setImage(data);
          return;
        } catch {
          // A missing or blocked image should not interrupt browsing.
        }
      }
    }
    const observer = new IntersectionObserver(
      (entries) => {
        if (!entries.some((entry) => entry.isIntersecting)) return;
        observer.disconnect();
        void load();
      },
      { rootMargin: "160px 0px" },
    );
    observer.observe(target);
    return () => {
      disposed = true;
      observer.disconnect();
    };
  }, [url, fallbackUrl]);

  return (
    <div ref={frame} className="h-full w-full">
      {image ? (
        <img
          src={image}
          className="h-full w-full object-cover"
          decoding="async"
          alt={title}
          onError={() => setImage("")}
        />
      ) : (
        <EmptyCover title={title} author="" format="" compact />
      )}
    </div>
  );
}
