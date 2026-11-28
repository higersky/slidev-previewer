// The sharing panel: one card per shared deck, each link with its own
// copy button and inline feedback.
import { invoke, t } from "./tauri.js";
import { icon, errorText } from "./dom.js";
import { toast } from "./toast.js";
import { refresh } from "./data.js";

const sharesEl = document.getElementById("shares");
const sharesPanel = document.getElementById("shares-panel");

export function renderShares(items) {
  sharesEl.replaceChildren();
  sharesPanel.hidden = items.length === 0;

  for (const item of items) {
    const row = document.createElement("li");
    row.className = "share-item";

    const head = document.createElement("div");
    head.className = "share-head";
    const title = document.createElement("span");
    title.className = "share-title";
    title.textContent = item.title || t("ui.untitled");

    const stop = document.createElement("button");
    stop.type = "button";
    stop.className = "share-stop";
    stop.append(icon("stop"), document.createTextNode(t("ui.stop_share")));
    stop.addEventListener("click", () => stopShare(item.path));
    head.append(title, stop);

    row.append(head);
    for (const url of item.urls) {
      const line = document.createElement("div");
      line.className = "share-link";
      const text = document.createElement("span");
      text.className = "share-url";
      text.textContent = url;
      text.title = url;
      const feedback = document.createElement("span");
      feedback.className = "copy-tip";
      feedback.setAttribute("role", "status");
      feedback.setAttribute("aria-live", "polite");
      const copy = document.createElement("button");
      copy.type = "button";
      copy.className = "icon-button";
      copy.title = t("ui.copy_link");
      copy.setAttribute("aria-label", t("ui.copy_link"));
      copy.append(icon("copy"));
      copy.addEventListener("click", () => reportCopy(copy, feedback, url));
      line.append(text, copy, feedback);
      row.append(line);
    }
    sharesEl.append(row);
  }
}

// Screen readers skip a message identical to the previous one from the same
// region; a no-break space keeps repeated copies announceable.
let lastCopyMessage = "";

const copyTimers = new WeakMap();
// Per-button sequence: a copy finishing after a newer one started must not
// overwrite the newer feedback.
const copySeq = new WeakMap();

async function reportCopy(button, tip, url) {
  clearTimeout(copyTimers.get(button));
  button.removeAttribute("data-copied");
  tip.textContent = "";
  const seq = (copySeq.get(button) ?? 0) + 1;
  copySeq.set(button, seq);
  const ok = await copyText(url);
  if (!ok || copySeq.get(button) !== seq) return;
  let message = t("ui.copied");
  if (message === lastCopyMessage) message += "\u00A0";
  lastCopyMessage = message;
  button.setAttribute("data-copied", "");
  requestAnimationFrame(() => {
    if (copySeq.get(button) !== seq) return;
    tip.textContent = message;
  });
  copyTimers.set(
    button,
    setTimeout(() => {
      button.removeAttribute("data-copied");
      tip.textContent = "";
    }, 2000),
  );
}

// Returns whether the clipboard write succeeded; the caller owns feedback.
async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const area = document.createElement("textarea");
    area.value = text;
    document.body.append(area);
    area.select();
    const copied = document.execCommand("copy");
    area.remove();
    if (copied) return true;
    toast(t("ui.copy_failed", { text }), "error");
    return false;
  }
}

export async function shareDeck(path) {
  try {
    await invoke("share_deck", { path });
    await refresh();
    toast(t("ui.share_started"), "ok");
  } catch (error) {
    toast(errorText(error), "error");
  }
}

export async function stopShare(path) {
  try {
    const stopped = await invoke("stop_share", { path });
    await refresh();
    toast(t(stopped ? "ui.share_stopped" : "ui.share_not_shared"), "info");
  } catch (error) {
    toast(errorText(error), "error");
  }
}
