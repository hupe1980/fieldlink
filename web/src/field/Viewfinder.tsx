import type { ReactNode } from "react";
import type { Stream } from "./stream";

/** The camera's picture. It is muted and plays inline, or a phone would open its own player. */
export function Viewfinder({ stream, label, children }: { stream: Stream; label: string; children?: ReactNode }) {
  return (
    <div className="e-view" data-state={stream.state}>
      <video ref={stream.video} aria-label={label} muted playsInline autoPlay />
      {children}
    </div>
  );
}
