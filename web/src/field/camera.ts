// The camera, and pictures as the service takes them. Every picture passes a
// canvas before it is sent: a canvas holds pixels only, so no position, device
// name, time or thumbnail of the original leaves the phone.

export type Camera = { stream: MediaStream; track: MediaStreamTrack; hasTorch: boolean };

/** The longest side of a picture taken from a file. */
export const FILE_EDGE = 2048;
/** The longest side the service takes. */
export const MAX_EDGE = 4096;
const QUALITY = 0.9;

export const cameraSupported = (): boolean => typeof navigator !== "undefined" && Boolean(navigator.mediaDevices?.getUserMedia);

/** Open the rear camera. Rejects when there is none or the person refuses it. */
export async function openCamera(): Promise<Camera> {
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: false,
    video: { facingMode: { ideal: "environment" }, width: { ideal: 1920 }, height: { ideal: 1080 } },
  });
  const track = stream.getVideoTracks()[0];
  if (!track) {
    closeStream(stream);
    throw new Error("no video track");
  }
  const capabilities = (track.getCapabilities?.() ?? {}) as { torch?: boolean };
  return { stream, track, hasTorch: capabilities.torch === true };
}

const closeStream = (stream: MediaStream) => {
  for (const track of stream.getTracks()) track.stop();
};

/** Stop the camera: its light goes out. */
export const closeCamera = (camera: Camera) => closeStream(camera.stream);

/** Switch the lamp. Returns whether the camera took the setting; the page keeps the state itself. */
export async function setTorch(camera: Camera, on: boolean): Promise<boolean> {
  try {
    await camera.track.applyConstraints({ advanced: [{ torch: on } as MediaTrackConstraintSet] });
    return true;
  } catch {
    return false;
  }
}

/** Draw `source` onto `canvas` at `width` × `height` and return the 2D context. */
function draw(canvas: HTMLCanvasElement, source: CanvasImageSource, width: number, height: number): CanvasRenderingContext2D | null {
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  context?.drawImage(source, 0, 0, width, height);
  return context;
}

/** A size no longer than `edge` on its long side, in the same proportions. */
export function fit(width: number, height: number, edge: number): { width: number; height: number } {
  const long = Math.max(width, height);
  if (long <= edge) return { width, height };
  return { width: Math.max(1, Math.round((width * edge) / long)), height: Math.max(1, Math.round((height * edge) / long)) };
}

/** The camera's picture right now, as pixels, at the size the still will have. `null` before the first frame. */
export function frame(video: HTMLVideoElement, canvas: HTMLCanvasElement): ImageData | null {
  if (video.readyState < 2 || video.videoWidth === 0) return null;
  const size = fit(video.videoWidth, video.videoHeight, MAX_EDGE);
  return draw(canvas, video, size.width, size.height)?.getImageData(0, 0, size.width, size.height) ?? null;
}

const encode = (canvas: HTMLCanvasElement): Promise<Blob> =>
  new Promise((resolve, reject) => canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error("no picture"))), "image/jpeg", QUALITY));

/** The camera's picture right now as a JPEG. */
export async function still(video: HTMLVideoElement, canvas: HTMLCanvasElement): Promise<Blob> {
  if (!frame(video, canvas)) throw new Error("no frame");
  return encode(canvas);
}

/**
 * A picture file of the phone as a JPEG of at most 2,048 pixels: decoded upright
 * (the browser applies the stored orientation), drawn, and encoded anew.
 */
export async function fromFile(file: Blob, canvas: HTMLCanvasElement): Promise<Blob> {
  const bitmap = await createImageBitmap(file);
  try {
    const size = fit(bitmap.width, bitmap.height, FILE_EDGE);
    if (!draw(canvas, bitmap, size.width, size.height)) throw new Error("no canvas");
    return await encode(canvas);
  } finally {
    bitmap.close();
  }
}

/** The pixels of a JPEG, as the service decodes it before it measures. */
export async function pixelsOf(picture: Blob, canvas: HTMLCanvasElement): Promise<ImageData> {
  const bitmap = await createImageBitmap(picture);
  try {
    const context = draw(canvas, bitmap, bitmap.width, bitmap.height);
    if (!context) throw new Error("no canvas");
    return context.getImageData(0, 0, bitmap.width, bitmap.height);
  } finally {
    bitmap.close();
  }
}
