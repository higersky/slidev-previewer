const invoke = window.__TAURI__?.core?.invoke;
const appWindow = window.__TAURI__?.window?.getCurrentWindow?.();

const recentsEl = document.getElementById("recents");
const emptyEl = document.getElementById("empty");
const clearMissingButton = document.getElementById("clear-missing");
const metaEl = document.getElementById("meta");
const toastsEl = document.getElementById("toasts");
const announcerEl = document.getElementById("announcer");
const sharesEl = document.getElementById("shares");
const sharesPanel = document.getElementById("shares-panel");
const menuEl = document.getElementById("menu");
const settingsPanel = document.getElementById("settings");
const settingsOpenButton = document.getElementById("settings-open");
const settingsBackButton = document.getElementById("settings-back");
const assocStatus = document.getElementById("assoc-status");
const assocDetail = document.getElementById("assoc-detail");
const assocToggle = document.getElementById("assoc-toggle");
const langSelect = document.getElementById("lang-select");
const minimizeButton = document.getElementById("window-minimize");
const maximizeButton = document.getElementById("window-maximize");
const maximizeIcon = document.getElementById("window-maximize-icon");
const closeButton = document.getElementById("window-close");

let messages = {};
let menuTrigger = null;
let associationState = null;
let windowRevealed = false;

function t(key, args = {}) {
  const template = messages[key] ?? key;
  return template.replace(/\{(\w+)\}/g, (match, name) =>
    Object.prototype.hasOwnProperty.call(args, name)
      ? String(args[name])
      : match,
  );
}

function applyMessages() {
  document.documentElement.lang = t("ui.locale");
  for (const element of document.querySelectorAll("[data-i18n]")) {
    element.textContent = t(element.dataset.i18n);
  }
  for (const element of document.querySelectorAll("[data-i18n-title]")) {
    element.title = t(element.dataset.i18nTitle);
  }
  for (const element of document.querySelectorAll("[data-i18n-aria]")) {
    element.setAttribute("aria-label", t(element.dataset.i18nAria));
  }
}

function icon(name) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("class", "icon");
  svg.setAttribute("aria-hidden", "true");
  const use = document.createElementNS("http://www.w3.org/2000/svg", "use");
  use.setAttribute("href", `#icon-${name}`);
  svg.append(use);
  return svg;
}

function formatBytes(bytes) {
  if (!bytes) return "0 B";
  const units = ["B", "KiB", "MiB", "GiB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return unit === 0 ? `${bytes} B` : `${value.toFixed(1)} ${units[unit]}`;
}

function formatWhen(seconds) {
  if (!seconds) return "";
  const locale = messages["ui.locale"];
  const diff = Math.max(0, Date.now() / 1000 - seconds);
  const relative = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  if (diff < 60) return relative.format(0, "second");
  if (diff < 3600) return relative.format(-Math.round(diff / 60), "minute");
  if (diff < 86400) return relative.format(-Math.round(diff / 3600), "hour");
  if (diff < 86400 * 7) return relative.format(-Math.round(diff / 86400), "day");
  return new Date(seconds * 1000).toLocaleDateString(locale, {
    dateStyle: "medium",
  });
}

function formatAbsolute(seconds) {
  if (!seconds) return "";
  return new Date(seconds * 1000).toLocaleString(messages["ui.locale"], {
    dateStyle: "medium",
    timeStyle: "short",
  });
}

function errorText(error) {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  try {
    return JSON.stringify(error);
  } catch {
    return String(error);
  }
}

// Announce through a live region that exists at load. ariaNotify() is
// preferred where available; otherwise write into the hidden announcer.
// Only the message is announced, plus a hint when the toast carries an
// action; control names are never read out.
function announce(message, hasAction) {
  const text = hasAction ? `${message} ${t("ui.actions_available")}` : message;
  if (typeof announcerEl.ariaNotify === "function") {
    announcerEl.ariaNotify(text);
    return;
  }
  // Clear first so an identical message is still a change and gets read.
  announcerEl.textContent = "";
  requestAnimationFrame(() => {
    announcerEl.textContent = text;
  });
}

function toast(message, kind = "info", action = null) {
  const element = document.createElement("div");
  element.className = `toast ${kind}`;
  const text = document.createElement("span");
  text.textContent = message;
  element.append(text);
  const dismiss = () => {
    clearTimeout(timer);
    // Hand focus to the next toast in DOM order (else the previous one)
    // before removal, or it drops to <body>.
    if (element.contains(document.activeElement)) {
      const neighbour =
        element.nextElementSibling ?? element.previousElementSibling;
      neighbour?.querySelector("button")?.focus();
    }
    element.remove();
  };
  if (action) {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = action.label;
    button.addEventListener("click", () => {
      dismiss();
      action.run();
    });
    element.append(button);
  }
  const close = document.createElement("button");
  close.type = "button";
  close.className = "toast-dismiss";
  close.setAttribute("aria-label", t("ui.dismiss"));
  close.append(icon("close"));
  close.addEventListener("click", dismiss);
  element.append(close);
  toastsEl.append(element);
  announce(message, Boolean(action));
  // Auto-dismiss waits while a control inside the toast holds focus.
  const timer = setTimeout(() => {
    if (element.contains(document.activeElement)) {
      // Moving between the toast's own buttons still fires focusout; only
      // a real departure dismisses.
      element.addEventListener("focusout", (event) => {
        if (!element.contains(event.relatedTarget)) dismiss();
      });
    } else {
      dismiss();
    }
  }, kind === "error" ? 9000 : 6000);
}

function render(items) {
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
    const parts = [formatBytes(item.size), formatWhen(item.opened_at)];
    if (!item.exists) parts.push(t("ui.moved"));
    meta.textContent = parts.filter(Boolean).join(" · ");
    meta.title = formatAbsolute(item.opened_at);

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
      if (!menuEl.hidden && menuTrigger === more) {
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

function renderShares(items) {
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

function menuItem(iconName, label, disabled, action) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "menu-item";
  button.setAttribute("role", "menuitem");
  button.disabled = disabled;
  button.append(icon(iconName), document.createTextNode(label));
  button.addEventListener("click", action);
  return button;
}

function openMenu(trigger, item) {
  closeMenu();
  menuEl.replaceChildren(
    menuItem("presenter", t("ui.presenter"), !item.exists, () => {
      closeMenu({ restoreFocus: true });
      openPresenter(item.path);
    }),
    menuItem("share", t("ui.share"), !item.exists, () => {
      closeMenu({ restoreFocus: true });
      shareDeck(item.path);
    }),
    menuItem("trash", t("ui.remove"), false, () => {
      closeMenu({ restoreFocus: true });
      removeRecent(item.path);
    }),
  );
  menuEl.hidden = false;

  const rect = trigger.getBoundingClientRect();
  const menuHeight = menuEl.offsetHeight;
  let top = rect.bottom + 6;
  if (top + menuHeight > window.innerHeight - 8) {
    top = Math.max(8, rect.top - menuHeight - 6);
  }
  menuEl.style.top = `${Math.round(top)}px`;
  menuEl.style.right = `${Math.round(
    Math.max(8, window.innerWidth - rect.right),
  )}px`;

  trigger.setAttribute("aria-expanded", "true");
  menuTrigger = trigger;
  menuEl.querySelector("button:not(:disabled)")?.focus();
}

function closeMenu({ restoreFocus = false } = {}) {
  if (menuEl.hidden) return;
  menuEl.hidden = true;
  if (menuTrigger) {
    menuTrigger.setAttribute("aria-expanded", "false");
    if (restoreFocus) menuTrigger.focus();
  }
  menuTrigger = null;
}

async function refresh() {
  // Give focus back to the trigger before render() snapshots it, so a
  // refresh while a menu is open keeps the keyboard user on that row.
  closeMenu({ restoreFocus: true });
  if (!invoke) return;
  try {
    const [recents, shares] = await Promise.all([
      invoke("list_recents"),
      invoke("list_shares"),
    ]);
    render(recents);
    renderShares(shares);
  } catch (error) {
    toast(errorText(error), "error");
  }
}

async function openDeck(path) {
  try {
    await invoke("open_deck", { path });
    await refresh();
  } catch (error) {
    toast(errorText(error), "error");
  }
}

async function openPresenter(path) {
  try {
    await invoke("open_presenter", { path });
  } catch (error) {
    toast(errorText(error), "error");
  }
}

async function shareDeck(path) {
  try {
    await invoke("share_deck", { path });
    await refresh();
    toast(t("ui.share_started"), "ok");
  } catch (error) {
    toast(errorText(error), "error");
  }
}

async function stopShare(path) {
  try {
    const stopped = await invoke("stop_share", { path });
    await refresh();
    toast(t(stopped ? "ui.share_stopped" : "ui.share_not_shared"), "info");
  } catch (error) {
    toast(errorText(error), "error");
  }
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

async function openDeckDialog() {
  try {
    await invoke("open_deck_dialog");
    await refresh();
  } catch (error) {
    toast(errorText(error), "error");
  }
}

async function removeRecent(path) {
  try {
    await invoke("remove_recent", { path });
    await refresh();
  } catch (error) {
    toast(errorText(error), "error");
  }
}

async function clearMissing() {
  try {
    const count = await invoke("remove_missing_recents");
    await refresh();
    if (count > 0) toast(t("ui.cleared_missing", { count }), "ok");
  } catch (error) {
    toast(errorText(error), "error");
  }
}

// --- New project wizard ---------------------------------------------
// The official scaffold (https://sli.dev/guide/) is an interactive CLI, so
// the wizard collects name / directory / package manager and hands them to a
// terminal window; the terminal owns the remaining prompts.

const newProjectDialog = document.getElementById("new-project-dialog");
const newProjectForm = document.getElementById("new-project-form");
const newProjectName = document.getElementById("new-project-name");
const newProjectDir = document.getElementById("new-project-dir");
const newProjectError = document.getElementById("new-project-error");
const newProjectManagers = document.getElementById("new-project-managers");
let scaffoldManagers = [];

function setNewProjectError(message) {
  newProjectError.textContent = message ?? "";
  newProjectError.hidden = !message;
}

function renderManagerChoices() {
  newProjectManagers.replaceChildren();
  for (const manager of scaffoldManagers) {
    const label = document.createElement("label");
    label.className = "manager-choice";
    const radio = document.createElement("input");
    radio.type = "radio";
    radio.name = "manager";
    radio.value = manager.name;
    // The guide recommends pnpm; preselect it when present, and fall back
    // to the first entry (e.g. npm-only) so Create always has a choice.
    radio.checked = manager.name === "pnpm" || scaffoldManagers[0] === manager;
    label.append(radio, document.createTextNode(manager.name));
    newProjectManagers.append(label);
  }
}

function openNewProjectDialog() {
  if (scaffoldManagers.length === 0) {
    toast(t("ui.new_no_manager"), "error");
    return;
  }
  setNewProjectError();
  renderManagerChoices();
  newProjectDialog.showModal();
}

function closeNewProjectDialog() {
  newProjectDialog.close();
}

newProjectForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  setNewProjectError();
  const name = newProjectName.value.trim();
  if (!name) return setNewProjectError(t("ui.new_name_required"));
  const dir = newProjectDir.value.trim();
  if (!dir) return setNewProjectError(t("ui.new_dir_required"));
  const chosen = newProjectManagers.querySelector("input:checked")?.value;
  if (!chosen) return setNewProjectError(t("ui.new_no_manager"));
  try {
    await invoke("start_scaffold", { manager: chosen, name, workdir: dir });
    closeNewProjectDialog();
    toast(t("ui.new_started"), "ok");
  } catch (error) {
    setNewProjectError(errorText(error));
  }
});

document.getElementById("new-project-browse").addEventListener("click", async () => {
  try {
    const dir = await invoke("pick_project_dir");
    if (dir) newProjectDir.value = dir;
  } catch {
   // Non-fatal: the picker just did not produce a directory.
  }
});

document.getElementById("new-project-cancel").addEventListener("click", closeNewProjectDialog);
// A click on the backdrop reports the <dialog> itself as the target, but so
// does a click on the card's own padding; only a point outside the card's
// box is the backdrop.
newProjectDialog.addEventListener("click", (event) => {
  const box = newProjectDialog.getBoundingClientRect();
  const outside =
    event.clientX < box.left ||
    event.clientX > box.right ||
    event.clientY < box.top ||
    event.clientY > box.bottom;
  if (outside) closeNewProjectDialog();
});
// The browser restores focus to the previously focused element; the wizard
// is always opened from the "New" button, so that is where focus lands.
newProjectDialog.addEventListener("close", () => {
  document.getElementById("new-slidev").focus();
});
async function packDist() {
  try {
    const result = await invoke("pack_dist_flow");
    if (!result) return;
    await refresh();
    toast(t("ui.packed", { path: result.output }), "ok", {
      label: t("ui.preview"),
      run: () => openDeck(result.output),
    });
  } catch (error) {
    toast(errorText(error), "error");
  }
}

async function loadSettings() {
  const state = await invoke("settings_state");
  langSelect.value = state.language_override ?? "";
  langSelect.disabled = false;
}

async function loadAssociation() {
  associationState = null;
  assocStatus.textContent = t("ui.assoc_checking");
  assocStatus.className = "setting-status";
  assocDetail.textContent = "";
  assocToggle.disabled = true;
  try {
    renderAssociation(await invoke("association_state"));
  } catch (error) {
    assocStatus.textContent = t("ui.assoc_check_failed");
    assocDetail.textContent = errorText(error);
  }
}

function renderAssociation(association) {
  associationState = association;
  if (!association.supported) {
    assocStatus.textContent = t("ui.assoc_unsupported");
    assocStatus.className = "setting-status";
    assocToggle.textContent = t("ui.assoc_enable");
    assocToggle.disabled = true;
  } else {
    assocStatus.textContent = association.registered
      ? t("ui.assoc_on")
      : t("ui.assoc_off");
    assocStatus.className = `setting-status${association.registered ? " ok" : ""}`;
    assocToggle.textContent = association.registered
      ? t("ui.assoc_disable")
      : t("ui.assoc_enable");
    assocToggle.disabled = false;
  }
  assocDetail.textContent = association.detail;
}

async function toggleAssociation() {
  if (!associationState?.supported) return;
  const enabled = !associationState.registered;
  assocToggle.disabled = true;
  assocStatus.textContent = t(
    enabled ? "ui.assoc_enabling" : "ui.assoc_disabling",
  );
  assocStatus.className = "setting-status";
  try {
    const association = await invoke("set_file_association", { enabled });
    renderAssociation(association);
    toast(
      t(enabled ? "ui.assoc_enabled_toast" : "ui.assoc_disabled_toast"),
      "ok",
    );
  } catch (error) {
    toast(errorText(error), "error");
    await loadAssociation();
  }
}

async function changeLanguage() {
  try {
    await invoke("set_language_override", {
      value: langSelect.value || null,
    });
    toast(t("ui.settings_saved"), "ok");
  } catch (error) {
    toast(errorText(error), "error");
    try {
      await loadSettings();
    } catch {
      // Keep the previous value if reloading also fails.
    }
  }
}

async function openSettings() {
  closeMenu();
  document.body.classList.add("settings-open");
  settingsPanel.hidden = false;
  settingsBackButton.focus();
  loadAssociation();
  try {
    await loadSettings();
  } catch (error) {
    toast(errorText(error), "error");
  }
}

function closeSettings() {
  document.body.classList.remove("settings-open");
  settingsPanel.hidden = true;
  settingsOpenButton.focus();
}

document.addEventListener("pointerdown", (event) => {
  if (menuEl.hidden) return;
  if (menuEl.contains(event.target) || menuTrigger?.contains(event.target)) {
    return;
  }
  closeMenu();
});

document.addEventListener("keydown", (event) => {
  if (menuEl.hidden) {
    if (event.key === "Escape" && !settingsPanel.hidden) {
      event.preventDefault();
      closeSettings();
    }
    return;
  }
  if (event.key === "Escape") {
    event.preventDefault();
    closeMenu({ restoreFocus: true });
    return;
  }
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    const items = [...menuEl.querySelectorAll("button:not(:disabled)")];
    if (!items.length) return;
    event.preventDefault();
    const current = items.indexOf(document.activeElement);
    const step = event.key === "ArrowDown" ? 1 : -1;
    items[(current + step + items.length) % items.length].focus();
  }
});

window.addEventListener("resize", () => closeMenu());
document.addEventListener("scroll", () => closeMenu(), true);

document.getElementById("open").addEventListener("click", openDeckDialog);
document.getElementById("empty-open").addEventListener("click", openDeckDialog);
document.getElementById("pack").addEventListener("click", packDist);
document.getElementById("refresh").addEventListener("click", refresh);
document.getElementById("clear-missing").addEventListener("click", clearMissing);
document.getElementById("new-slidev").addEventListener("click", openNewProjectDialog);
document.getElementById("settings-open").addEventListener("click", openSettings);
document.getElementById("settings-back").addEventListener("click", closeSettings);
document.getElementById("assoc-toggle").addEventListener("click", toggleAssociation);
document.getElementById("lang-select").addEventListener("change", changeLanguage);

function initWindowControls() {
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

async function syncMaximizeState() {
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

async function revealWindow() {
  if (windowRevealed || !appWindow) return;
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
    windowRevealed = true;
  } catch {
    // Keep the flag clear so the fallback timer can retry.
  }
}

document.addEventListener("keydown", (event) => {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "o") {
    event.preventDefault();
    openDeckDialog();
  }
  if ((event.ctrlKey || event.metaKey) && event.key === ",") {
    event.preventDefault();
    openSettings();
  }
});

async function init() {
  if (!invoke) {
    document.querySelector(".titlebar")?.remove();
    metaEl.textContent = t("ui.tauri_unavailable");
    return;
  }
  let launchDeck = false;
  try {
    const info = await invoke("app_info");
    messages = info.messages ?? {};
    launchDeck = info.launch_deck === true;
    if (info.backdrop) {
      document.documentElement.dataset.backdrop = "mica";
    }
    if (info.custom_chrome) {
      document.documentElement.dataset.chrome = "custom";
      initWindowControls();
    } else {
      document.querySelector(".titlebar")?.remove();
    }
    applyMessages();
    if (info.custom_chrome) {
      syncMaximizeState();
    }
    metaEl.textContent = t("ui.meta", {
      version: info.version,
      extension: info.extension,
    });
    invoke("detect_scaffold_managers")
      .then((managers) => {
        scaffoldManagers = managers ?? [];
        document.getElementById("new-slidev").hidden = scaffoldManagers.length === 0;
      })
      .catch(() => {});
  } catch {
    // Non-fatal: the version line is cosmetic.
    document.querySelector(".titlebar")?.remove();
  }
  if (!launchDeck) {
    setTimeout(revealWindow, 3000);
  }
  await refresh();
  window.addEventListener("focus", refresh);
  if (!launchDeck) {
    await revealWindow();
  }
}

init();
