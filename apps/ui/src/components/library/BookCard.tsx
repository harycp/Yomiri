import { displayAuthor, tr } from "../../lib/i18n";
import { useEffect, useState } from "react";
import {
  ChartNoAxesColumn,
  CheckCircle2,
  FileEdit,
  Folder,
  Heart,
  MoreHorizontal,
  Package,
  Pin,
  RotateCcw,
  Send,
  Trash2,
} from "lucide-react";
import {
  type Book,
  type ReadingProgress,
  type Shelf,
  buildYomiriUrl,
} from "../../lib/tauri";
import { useYomiriStore, type LibraryViewMode } from "../../store/useYomiriStore";
import { EmptyCover } from "./EmptyCover";

interface BookCardProps {
  book: Book;
  viewMode: LibraryViewMode;
  protocolOrigin: string;
  progress?: ReadingProgress;
  shelves: Shelf[];
  isTrash?: boolean;
  onOpen: (bookId: string) => void;
  onToggleFavorite: (book: Book) => void;
  onTogglePinned: (book: Book) => void;
  onReadStatus?: (bookId: string, status: "finished" | "unread" | "reread") => void;
  onEditMetadata?: (book: Book) => void;
  onSendToKindle?: (book: Book) => void;
  onExportHdz?: (bookId: string) => void;
  onMoveToTrash: (bookId: string) => void;
  onRestore?: (bookId: string) => void;
  onDeletePermanent?: (bookId: string) => void;
  onAssignShelf: (shelfId: string, bookId: string) => void;
}

function formatFileSize(bytes: number): string {
  if (bytes <= 0) return "—";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function stripHtml(input?: string | null): string {
  if (!input) return "";
  return input
    .replace(/<[^>]*>/g, " ")
    .replace(/&nbsp;/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

interface MenuEntry {
  key: string;
  label: string;
  icon?: React.ReactNode;
  danger?: boolean;
  onSelect: () => void;
}

export function BookCard({
  book,
  viewMode,
  protocolOrigin,
  progress,
  shelves,
  isTrash = false,
  onOpen,
  onToggleFavorite,
  onTogglePinned,
  onReadStatus,
  onEditMetadata,
  onSendToKindle,
  onExportHdz,
  onMoveToTrash,
  onRestore,
  onDeletePermanent,
  onAssignShelf,
}: BookCardProps) {
  const [coverFailed, setCoverFailed] = useState(false);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);

  const coverUrl = book.cover_hash
    ? buildYomiriUrl(protocolOrigin, `cover/${book.id}?v=${book.cover_hash}`)
    : null;

  useEffect(() => {
    setCoverFailed(false);
  }, [coverUrl]);

  const rawPct = Math.min(100, Math.max(0, progress?.percentage ?? 0));
  const isFinished = Boolean(progress?.cycle?.finished_at);
  const progressLabel = isTrash
    ? formatFileSize(book.file_size)
    : isFinished
      ? tr("Selesai")
      : progress
        ? `${rawPct.toFixed(rawPct < 10 ? 2 : 1)}%`
        : tr("Baru");

  const entries: MenuEntry[] = isTrash
    ? [
        {
          key: "restore",
          label: tr("Pulihkan"),
          icon: <RotateCcw className="h-4 w-4" />,
          onSelect: () => onRestore?.(book.id),
        },
        {
          key: "purge",
          label: tr("Hapus Permanen"),
          icon: <Trash2 className="h-4 w-4" />,
          danger: true,
          onSelect: () => onDeletePermanent?.(book.id),
        },
      ]
    : [
        {
          key: "open",
          label: tr("Buka"),
          onSelect: () => onOpen(book.id),
        },
        {
          key: "journey",
          label: tr("Perjalanan baca"),
          icon: <ChartNoAxesColumn className="h-4 w-4" />,
          onSelect: () => useYomiriStore.getState().showJourney(book.id),
        },
        {
          key: "fav",
          label: book.is_favorite
            ? tr("Hapus dari Favorit")
            : tr("Tambah ke Favorit"),
          icon: <Heart className="h-4 w-4" />,
          onSelect: () => onToggleFavorite(book),
        },
        {
          key: "pin",
          label: book.is_pinned ? tr("Lepas Sematan") : tr("Sematkan di Atas"),
          icon: <Pin className="h-4 w-4" />,
          onSelect: () => onTogglePinned(book),
        },
        ...(onReadStatus && isFinished ? [{
          key: "reread",
          label: tr("Baca ulang dari awal"),
          icon: <RotateCcw className="h-4 w-4" />,
          onSelect: () => onReadStatus(book.id, "reread"),
        }] : []),
        ...(onReadStatus ? [{
          key: "done",
          label: isFinished ? tr("Tandai Belum Dibaca") : tr("Tandai Selesai"),
          icon: <CheckCircle2 className="h-4 w-4" />,
          onSelect: () => onReadStatus(book.id, isFinished ? "unread" : "finished"),
        }] : []),
        ...(onEditMetadata
          ? [
              {
                key: "metadata",
                label: tr("Edit Metadata & Sampul"),
                icon: <FileEdit className="h-4 w-4" />,
                onSelect: () => onEditMetadata(book),
              },
            ]
          : []),
        ...(onSendToKindle
          ? [
              {
                key: "kindle",
                label: tr("Kirim ke Kindle"),
                icon: <Send className="h-4 w-4" />,
                onSelect: () => onSendToKindle(book),
              },
            ]
          : []),
        ...(onExportHdz
          ? [
              {
                key: "hdz",
                label: tr("Ekspor Paket .hdz"),
                icon: <Package className="h-4 w-4" />,
                onSelect: () => onExportHdz(book.id),
              },
            ]
          : []),
        ...shelves.map((shelf) => ({
          key: `shelf-${shelf.id}`,
          label: tr("Tambah ke Rak: {0}", shelf.name),
          icon: <Folder className="h-4 w-4" />,
          onSelect: () => onAssignShelf(shelf.id, book.id),
        })),
        {
          key: "trash",
          label: tr("Pindahkan ke Sampah"),
          icon: <Trash2 className="h-4 w-4" />,
          danger: true,
          onSelect: () => onMoveToTrash(book.id),
        },
      ];

  const openMenuAt = (
    clientX: number,
    clientY: number,
    anchorRight = false,
  ) => {
    const width = 236;
    const height = entries.length * 34 + 14;
    let x = anchorRight ? clientX - width : clientX;
    x = Math.max(8, Math.min(x, window.innerWidth - width - 8));
    let y = clientY + 6;
    if (y + height > window.innerHeight - 8) {
      y = Math.max(8, clientY - height - 6);
    }
    setMenu({ x, y });
  };

  const menuButton = (
    <button
      type="button"
      title={tr("Opsi buku")}
      onClick={(e) => {
        e.stopPropagation();
        const r = e.currentTarget.getBoundingClientRect();
        openMenuAt(r.right, r.bottom, true);
      }}
      className="hr-icon-btn !h-7 !w-7 shrink-0"
    >
      <MoreHorizontal className="h-[18px] w-[18px]" />
    </button>
  );

  const menuLayer = menu && (
    <>
      <div
        className="fixed inset-0 z-40"
        onClick={() => setMenu(null)}
        onContextMenu={(e) => {
          e.preventDefault();
          setMenu(null);
        }}
      />
      <div
        className="hr-menu fixed z-50 w-[236px]"
        style={{ left: menu.x, top: menu.y, maxHeight: "calc(100dvh - 16px)", overflowY: "auto" }}
      >
        {entries.map((entry) => (
          <button
            key={entry.key}
            type="button"
            data-danger={entry.danger ? "true" : "false"}
            className="hr-menu-item"
            onClick={() => {
              setMenu(null);
              entry.onSelect();
            }}
          >
            <span className="flex h-4 w-4 shrink-0 items-center justify-center opacity-80">
              {entry.icon}
            </span>
            <span className="truncate">{entry.label}</span>
          </button>
        ))}
      </div>
    </>
  );

  const coverNode = (
    <div className="hr-cover aspect-[2/3.05] w-full">
      {coverUrl && !coverFailed ? (
        <img
          src={coverUrl}
          alt={book.title}
          loading="lazy"
          draggable={false}
          onError={() => setCoverFailed(true)}
          className="h-full w-full object-cover"
        />
      ) : (
        <EmptyCover
          title={book.title}
          author={displayAuthor(book.author)}
          format={book.format}
        />
      )}
      {book.is_pinned && !isTrash && (
        <span
          className="absolute top-1.5 right-1.5 flex h-5 w-5 items-center justify-center rounded-full"
          style={{ backgroundColor: "rgba(0,0,0,0.55)", color: "#f1f1f1" }}
        >
          <Pin className="h-3 w-3" />
        </span>
      )}
    </div>
  );

  const onContext = (e: React.MouseEvent) => {
    e.preventDefault();
    openMenuAt(e.clientX, e.clientY);
  };

  if (viewMode === "list") {
    return (
      <div
        onContextMenu={onContext}
        className="group flex items-center gap-4 rounded-lg px-3 py-2 transition-colors hover:bg-[var(--hr-hover)]"
      >
        <button
          type="button"
          disabled={isTrash}
          onClick={() => onOpen(book.id)}
          className="flex min-w-0 flex-1 items-center gap-4 text-left disabled:cursor-default"
        >
          <div className="w-9 shrink-0">{coverNode}</div>
          <div className="min-w-0 flex-1">
            <div className="truncate text-[13.5px] font-medium">
              {book.title}
            </div>
            <div
              className="truncate text-[12px]"
              style={{ color: "var(--hr-text-muted)" }}
            >
              {displayAuthor(book.author)}
            </div>
          </div>
        </button>
        <span
          className="hidden w-14 shrink-0 text-[11px] tracking-wide uppercase sm:block"
          style={{ color: "var(--hr-text-faint)" }}
        >
          {book.format}
        </span>
        <span
          className="hidden w-20 shrink-0 text-right text-[12px] md:block"
          style={{ color: "var(--hr-text-faint)" }}
        >
          {formatFileSize(book.file_size)}
        </span>
        <span
          className="w-16 shrink-0 text-right text-[12px]"
          style={{ color: "var(--hr-text-muted)" }}
        >
          {progressLabel}
        </span>
        {menuButton}
        {menuLayer}
      </div>
    );
  }

  if (viewMode === "card") {
    const desc = stripHtml(book.description);
    return (
      <div
        onContextMenu={onContext}
        className="flex gap-4 rounded-xl p-3 transition-colors hover:bg-[var(--hr-hover)]"
      >
        <button
          type="button"
          disabled={isTrash}
          onClick={() => onOpen(book.id)}
          className="hr-cover-wrap w-[92px] shrink-0 self-start disabled:cursor-default"
        >
          {coverNode}
        </button>
        <div className="flex min-w-0 flex-1 flex-col py-0.5">
          <button
            type="button"
            disabled={isTrash}
            onClick={() => onOpen(book.id)}
            className="line-clamp-2 text-left text-[14.5px] leading-snug font-semibold disabled:cursor-default"
            title={book.title}
          >
            {book.title}
          </button>
          <div
            className="mt-0.5 truncate text-[12.5px]"
            style={{ color: "var(--hr-text-muted)" }}
          >
            {displayAuthor(book.author)}
          </div>
          {desc && (
            <p
              className="mt-2 line-clamp-2 text-[12px] leading-relaxed"
              style={{ color: "var(--hr-text-faint)" }}
            >
              {desc}
            </p>
          )}
          <div className="mt-auto flex items-center gap-2 pt-3">
            <span
              className="text-[11px] tracking-wide uppercase"
              style={{ color: "var(--hr-text-faint)" }}
            >
              {book.format} · {formatFileSize(book.file_size)}
            </span>
            <span
              className="ml-auto text-[12px]"
              style={{ color: "var(--hr-text-muted)" }}
            >
              {progressLabel}
            </span>
          </div>
          {!isTrash && (
            <div
              className="mt-1.5 h-[3px] w-full overflow-hidden rounded-full"
              style={{ backgroundColor: "var(--hr-border)" }}
            >
              <div
                className="h-full rounded-full"
                style={{
                  width: `${rawPct}%`,
                  backgroundColor: "var(--hr-text-muted)",
                }}
              />
            </div>
          )}
        </div>
        <div className="self-start">{menuButton}</div>
        {menuLayer}
      </div>
    );
  }

  return (
    <div
      onContextMenu={onContext}
      className="hr-cover-wrap flex min-w-0 flex-col"
    >
      <button
        type="button"
        disabled={isTrash}
        onClick={() => onOpen(book.id)}
        className="block w-full text-left disabled:cursor-default"
        title={book.title}
      >
        {coverNode}
      </button>
      <div
        className="mt-3 line-clamp-2 text-[13px] leading-[1.35] font-medium break-words"
        style={{ minHeight: "2.7em" }}
        title={book.title}
      >
        {book.title}
      </div>
      <div className="mt-1.5 flex items-center justify-between gap-1">
        <span
          className="text-[12px]"
          style={{
            color: isFinished ? "var(--hr-green)" : "var(--hr-text-muted)",
          }}
        >
          {progressLabel}
        </span>
        {menuButton}
      </div>
      {menuLayer}
    </div>
  );
}
