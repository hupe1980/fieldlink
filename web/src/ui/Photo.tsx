import { useEffect, useRef, useState } from "react";

type Props = {
  /** What tells one photo from another: its digest. */
  id: string;
  /** Fetches the bytes with the reader's credential. */
  load: () => Promise<Blob>;
  alt: string;
  /** Said in place of a photo that could not be fetched. */
  failed: string;
  width?: number | undefined;
  height?: number | undefined;
  className?: string | undefined;
};

/**
 * A photo of the service. An `<img>` cannot send a credential, so the bytes are
 * fetched and shown from an address that lives in this page only; it is given
 * up when the photo leaves the screen, and nothing ever navigates to it. A photo
 * far below the visible part is fetched only once it comes near.
 */
export function Photo({ id, load, alt, failed, width, height, className }: Props) {
  const [shown, setShown] = useState<{ id: string; url?: string; failed?: true } | null>(null);
  const [near, setNear] = useState(() => typeof IntersectionObserver === "undefined");
  const holder = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    const node = holder.current;
    if (near || !node) return;
    const observer = new IntersectionObserver((entries) => entries.some((entry) => entry.isIntersecting) && setNear(true), { rootMargin: "600px 0px" });
    observer.observe(node);
    return () => observer.disconnect();
  }, [near]);
  useEffect(() => {
    if (!near) return;
    let live = true;
    let url: string | undefined;
    load().then(
      (blob) => {
        if (!live) return;
        url = URL.createObjectURL(blob);
        setShown({ id, url });
      },
      () => live && setShown({ id, failed: true }),
    );
    return () => {
      live = false;
      if (url) URL.revokeObjectURL(url);
    };
    // The digest names the bytes: a new `load` for the same photo fetches nothing again.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, near]);

  const now = shown?.id === id ? shown : null;
  const ratio = width && height ? { aspectRatio: `${width} / ${height}` } : undefined;
  if (now?.failed) {
    return (
      <span className={`photo photo-failed ${className ?? ""}`} style={ratio} role="img" aria-label={`${alt} – ${failed}`}>
        {failed}
      </span>
    );
  }
  // A photo far below waits to be near before it is fetched; it is busy only while it is.
  if (!now?.url) return <span ref={holder} className={`photo skeleton ${className ?? ""}`} style={ratio} role="img" aria-label={alt} {...(near ? { "aria-busy": true } : {})} />;
  return <img className={`photo ${className ?? ""}`} src={now.url} alt={alt} width={width} height={height} decoding="async" />;
}
