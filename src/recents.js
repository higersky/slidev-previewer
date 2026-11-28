// The recents list: rows, the empty state, and the deck actions reachable
// from a row or the row menu.
import { invoke, t, locale } from "./tauri.js";
import {
  icon,
  formatBytes,
  formatWhen,
  formatAbsolute,
  errorText,
} from "./dom.js";
import { toast } from "./toast.js";
import { openMenu, closeMenu, isMenuOpenOn } from "./menu.js";
import { refresh } from "./data.js";

const recentsEl = document.getElementById("recents");
const emptyEl = document.getElementById("empty");
const clearMissingButton = document.getElementById("clear-missing");

export function renderRecents(items) {
  // The list is rebuilt from scratch; remember which control had focus so a
  // refresh triggered by window focus does not drop keyboard users to <body>.
  const focused = recentsEl.contains(document.activeElement)
    ? document.activeElement
    : null;
  const focusedPath = focused?.closest(".recents-item")?.dataset.path;
  const focusedClass = focused?.className;
  const focusedIndex = focused
    ? [...recentsEl.children].indexOf(focused.closest(".recents-item"))
    : -1;

  recentsEl.replaceChildren();
  emptyEl.hidden = items.length > 0;
  // The sweep button only appears when there is something to sweep;
  // otherwise it is noise next to the refresh action.
  clearMissingButton.hidden = !items.some((item) => !item.exists);

  for (const item of items) {
    const row = document.createElement("li");
    row.className = item.exists ? "recents-item" : "recents-item missing";
    row.dataset.path = item.path;

    const open = document.createElement("button");
    open.type = "button";
    open.className = "deck";
    open.disabled = !item.exists;
    open.title = item.exists
      ? item.path
      : t("ui.moved_tip", { path: item.path });
    open.addEventListener("click", () => openDeck(item.path));

    const badge = document.createElement("span");
    badge.className = "deck-badge";
    badge.append(icon("deck"));

    const body = document.createElement("span");
    body.className = "deck-body";

    const titleRow = document.createElement("span");
    titleRow.className = "deck-title-row";

    const title = document.createElement("span");
    title.className = "deck-title";
    title.textContent = item.title || t("ui.untitled");

    const meta = document.createElement("span");
    meta.className = "deck-meta";
    const parts = [formatBytes(item.size), formatWhen(item.opened_at, locale)];
    if (!item.exists) parts.push(t("ui.moved"));
    meta.textContent = parts.filter(Boolean).join(" · ");
    meta.title = formatAbsolute(item.opened_at, locale);

    titleRow.append(title, meta);

    const path = document.createElement("span");
    path.className = "deck-path";
    path.textContent = item.path;

    body.append(titleRow, path);
    open.append(badge, body);

    const more = document.createElement("button");
    more.type = "button";
    more.className = "icon-button row-more";
    more.title = t("ui.more");
    more.setAttribute(
      "aria-label",
      `${item.title || t("ui.untitled")} — ${t("ui.more")}`,
    );
    more.setAttribute("aria-haspopup", "menu");
    more.setAttribute("aria-expanded", "false");
    more.append(icon("more"));
    more.addEventListener("click", () => {
      if (isMenuOpenOn(more)) {
        closeMenu({ restoreFocus: true });
        return;
      }
      openMenu(more, item);
    });

    row.append(open, more);
    recentsEl.append(row);
  }
  // Same row if it survived; otherwise the row now at that position (or the
  // last one), so removing an entry never drops focus to <body>.
  if (!focused) return;
  const rows = [...recentsEl.children];
  const target =
    rows.find((row) => row.dataset.path === focusedPath) ??
    rows[Math.min(focusedIndex, rows.length - 1)];
  const selector = focusedClass.split(" ").map((name) => `.${name}`).join("");
  target?.querySelector(selector)?.focus({ preventScroll: true });
}

export async function openDeck(path) {
  try {
    await invoke("open_deck", { path });
    await refresh();
  } catch (error) {
    toast(errorText(error), "error");
  }
}

export async function openPresenter(path) {
  try {
    await invoke("open_presenter", { path });
  } catch (error) {
    toast(errorText(error), "error");
  }
}

export async function bundleDeck(path) {
  try {
    const result = await invoke("bundle_deck_flow", { path });
    if (!result) return;
    toast(
      t("ui.bundled", { path: result.output, size: formatBytes(result.bundle_bytes) }),
      "ok",
    );
  } catch (error) {
    toast(errorText(error), "error");
  }
}

export async function removeRecent(path) {
  try {
    await invoke("remove_recent", { path });
    await refresh();
  } catch (error) {
    toast(errorText(error), "error");
  }
}

export async function openDeckDialog() {
  try {
    await invoke("open_deck_dialog");
    await refresh();
  } catch (error) {
    toast(errorText(error), "error");
  }
}

export async function clearMissing() {
  try {
    const count = await invoke("remove_missing_recents");
    await refresh();
    if (count > 0) toast(t("ui.cleared_missing", { count }), "ok");
  } catch (error) {
    toast(errorText(error), "error");
  }
}
