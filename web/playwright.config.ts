// End-to-end runs against a service in development mode with a fresh database:
//
//   just dev            (in another terminal)
//   npm run e2e         (E2E_BASE_URL overrides http://127.0.0.1:8080)
//
// PW_CHANNEL=chrome uses an installed Chrome instead of Playwright's Chromium.
import { copyFileSync, existsSync, mkdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { defineConfig, devices } from "@playwright/test";

const baseURL = process.env.E2E_BASE_URL ?? "http://127.0.0.1:8080";
const channel = process.env.PW_CHANNEL;

// Einsatz gets a camera that needs no person and no permission prompt. Where the
// sample photos exist, the camera shows the sharp picture of the old meter
// (Chromium plays a file of JPEG frames; one frame is a file of them).
const sample = resolve(import.meta.dirname, "../examples/musterstadt/fotos/alt-zaehler.jpg");
const camera = ["--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream"];
if (existsSync(sample)) {
  const frames = join(tmpdir(), "fieldlink-e2e");
  mkdirSync(frames, { recursive: true });
  copyFileSync(sample, join(frames, "camera.mjpeg"));
  camera.push(`--use-file-for-fake-video-capture=${join(frames, "camera.mjpeg")}`);
}

export default defineConfig({
  testDir: "e2e",
  outputDir: "test-results",
  fullyParallel: false,
  workers: 1,
  retries: 0,
  // A test walks a whole road and reads every screen with axe in both schemes.
  timeout: 240_000,
  reporter: [["list"]],
  use: { baseURL, trace: "retain-on-failure", locale: "de-DE", ...(channel ? { channel } : {}) },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"], ...(channel ? { channel } : {}), launchOptions: { args: camera } } }],
});
