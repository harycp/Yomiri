import { useState } from "react";
import { type Book, buildYomiriUrl } from "../../lib/tauri";
import { useYomiriStore } from "../../store/useYomiriStore";
import { EmptyCover } from "./EmptyCover";

export function JourneyCover({ book }: { book: Book }) {
  const origin = useYomiriStore((s) => s.appInfo?.protocol_origin);
  const [failed, setFailed] = useState(false);
  return (
    <div className="relative aspect-[2/3] w-full overflow-hidden rounded shadow-md">
      {book.cover_hash && origin && !failed ? (
        <img
          alt=""
          src={buildYomiriUrl(
            origin,
            "cover/" + book.id + "?v=" + book.cover_hash,
          )}
          onError={() => setFailed(true)}
          className="h-full w-full object-cover"
        />
      ) : (
        <EmptyCover
          compact
          title={book.title}
          author={book.author}
          format={book.format}
        />
      )}
    </div>
  );
}
