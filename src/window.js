// The custom title bar's window controls.
import { appWindow, t } from "./tauri.js";

const minimizeButton = document.getElementById("window-minimize");
const maximizeButton = document.getElementById("window-maximize");
const maximizeIcon = document.getElementById("window-maximize-icon");
const closeButton = document.getElementById("window-close");

let revealed = false;

export function initWindowControls() {
  if (!appWindow) {
    document.querySelector(".window-controls")?.remove();
    return;
  }
  const run = (action) => {
    action().catch(() => {});
  };
  minimizeButton.addEventListener("click", () => run(() => appWindow.minimize()));
  maximizeButton.addEventListener("click", () =>
    run(() => appWindow.toggleMaximize()),
  );
  closeButton.addEventListener("click", () => run(() => appWindow.close()));
  syncMaximizeState();
  Promise.resolve(appWindow.onResized(() => syncMaximizeState())).catch(
    () => {},
  );
}

export async function syncMaximizeState() {
  try {
    const maximized = await appWindow.isMaximized();
    maximizeIcon.setAttribute(
      "href",
      maximized ? "#icon-restore" : "#icon-maximize",
    );
    const label = t(maximized ? "ui.window_restore" : "ui.window_maximize");
    maximizeButton.title = label;
    maximizeButton.setAttribute("aria-label", label);
  } catch {
    // Window chrome is cosmetic; keep the previous glyph.
  }
}

// Show the window once the first frame has painted, so it never appears
// half-rendered. Safe to call repeatedly until it succeeds.
export async function revealWindow() {
  if (revealed || !appWindow) return;
  await new Promise((resolve) => {
    let settled = false;
    const done = () => {
      if (!settled) {
        settled = true;
        resolve();
      }
    };
    requestAnimationFrame(() => requestAnimationFrame(done));
    setTimeout(done, 250);
  });
  try {
    await appWindow.show();
    revealed = true;
  } catch {
    // Keep the flag clear so the fallback timer can retry.
  }
}
