// The camera on a screen: opened when the screen wants it, closed when the
// screen goes or the page is hidden, so its light never stays on behind a
// locked phone. On top of the picture: the live measure, and reading codes.
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { cameraSupported, closeCamera, frame, openCamera, setTorch, still, type Camera } from "./camera";
import { measure, type Measure } from "./domain";
import { codeReader, readCode } from "./scan";

/** `none`: there is no camera, or the person refused it. */
export type StreamState = "off" | "starting" | "live" | "none";

const subscribeVisible = (listener: () => void) => {
  document.addEventListener("visibilitychange", listener);
  return () => document.removeEventListener("visibilitychange", listener);
};
const usePageVisible = () => useSyncExternalStore(subscribeVisible, () => document.visibilityState !== "hidden");

/** How often the picture is looked at: four times a second. */
const TICK = 250;

export type Stream = {
  state: StreamState;
  /** Give this to the `<video>` that shows the picture. */
  video: (element: HTMLVideoElement | null) => void;
  element: HTMLVideoElement | null;
  hasLamp: boolean;
  lamp: boolean;
  toggleLamp: () => void;
  /** The picture right now as a JPEG. */
  take: () => Promise<Blob>;
};

/** The rear camera while `wanted` holds and the page is visible. */
export function useStream(wanted: boolean): Stream {
  const visible = usePageVisible();
  const [camera, setCamera] = useState<Camera | null>(null);
  const [state, setState] = useState<StreamState>("off");
  const [element, setElement] = useState<HTMLVideoElement | null>(null);
  const [lamp, setLamp] = useState(false);
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const on = wanted && visible;

  useEffect(() => {
    if (!on) return;
    if (!cameraSupported()) {
      setState("none");
      return;
    }
    let live = true;
    let opened: Camera | null = null;
    setState("starting");
    openCamera().then(
      (next) => {
        if (!live) return closeCamera(next);
        opened = next;
        setCamera(next);
        setState("live");
      },
      () => live && setState("none"),
    );
    return () => {
      live = false;
      if (opened) closeCamera(opened);
      setCamera(null);
      setLamp(false);
      setState("off");
    };
  }, [on]);

  useEffect(() => {
    if (!element || !camera) return;
    element.srcObject = camera.stream;
    void element.play().catch(() => undefined);
    return () => {
      element.srcObject = null;
    };
  }, [element, camera]);

  const toggleLamp = useCallback(() => {
    if (!camera) return;
    const next = !lamp;
    // The camera's own report of the lamp is not reliable everywhere: the page keeps the state.
    void setTorch(camera, next).then((taken) => taken && setLamp(next));
  }, [camera, lamp]);

  const take = useCallback(async () => {
    if (!element) throw new Error("no picture");
    canvas.current ??= document.createElement("canvas");
    return still(element, canvas.current);
  }, [element]);

  return { state, video: setElement, element, hasLamp: camera?.hasTorch ?? false, lamp, toggleLamp, take };
}

/** Sharpness and brightness of the camera's picture, four times a second, by the service's own function. */
export function useLiveMeasure(stream: Stream, wanted: boolean): Measure | null {
  const [found, setFound] = useState<Measure | null>(null);
  const { element, state } = stream;
  const on = wanted && state === "live" && element !== null;
  useEffect(() => {
    if (!on || !element) return;
    const canvas = document.createElement("canvas");
    let busy = false;
    let live = true;
    const timer = setInterval(() => {
      if (busy) return;
      const pixels = frame(element, canvas);
      if (!pixels) return;
      busy = true;
      measure(pixels.data, pixels.width, pixels.height)
        .then((next) => live && setFound(next))
        // Without the module there is no bar; the service still decides.
        .catch(() => live && setFound(null))
        .finally(() => {
          busy = false;
        });
    }, TICK);
    return () => {
      live = false;
      clearInterval(timer);
      setFound(null);
    };
  }, [on, element]);
  return on ? found : null;
}

/** Whether this browser reads codes: `null` until it has been asked. */
export function useCanReadCodes(): boolean | null {
  const [can, setCan] = useState<boolean | null>(null);
  useEffect(() => {
    let live = true;
    void codeReader().then((reader) => live && setCan(reader !== null));
    return () => {
      live = false;
    };
  }, []);
  return can;
}

/** Hand every code the camera sees to `onRead`, as it was read. */
export function useCodes(stream: Stream, wanted: boolean, onRead: (text: string) => void) {
  const { element, state } = stream;
  const on = wanted && state === "live" && element !== null;
  const handler = useRef(onRead);
  useEffect(() => {
    handler.current = onRead;
  });
  useEffect(() => {
    if (!on || !element) return;
    let live = true;
    let busy = false;
    let timer: ReturnType<typeof setInterval> | undefined;
    void codeReader().then((reader) => {
      if (!reader || !live) return;
      timer = setInterval(() => {
        if (busy) return;
        busy = true;
        void readCode(reader, element)
          .then((text) => live && text && handler.current(text))
          .finally(() => {
            busy = false;
          });
      }, TICK);
    });
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [on, element]);
}
