import { useState } from "react";
import { Image, Loader2 } from "lucide-react";
import { previewCover } from "../../lib/tauri";

export function CoverPreview({
  url,
  title,
  onError,
}: {
  url: string;
  title: string;
  onError: (message: string) => void;
}) {
  const [image, setImage] = useState("");
  const [busy, setBusy] = useState(false);
  async function load() {
    setBusy(true);
    try {
      setImage(await previewCover(url));
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  }
  if (image)
    return (
      <img src={image} className="h-full w-full object-cover" alt={title} />
    );
  return (
    <button
      type="button"
      disabled={busy}
      className="flex h-full w-full flex-col items-center justify-center gap-1 text-[10px] text-[var(--hr-text-muted)] hover:bg-[var(--hr-hover)]"
      onClick={() => void load()}
      aria-label={"Lihat sampul " + title}
    >
      {busy ? (
        <Loader2 className="h-4 w-4 animate-spin" />
      ) : (
        <Image size={16} />
      )}
      Sampul
    </button>
  );
}
