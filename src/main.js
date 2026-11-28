// Application entry: wires the components, renders the locale strings and
// runs init(). Imports the stylesheet so Vite bundles it.
import "./styles.css";
import { invoke, appWindow, t, setMessages } from "./tauri.js";
import { errorText } from "./dom.js";
import { toast } from "./toast.js";
import { refresh } from "./data.js";
import { openDeckDialog, clearMissing, openDeck } from "./recents.js";
import { openSettings } from "./settings.js";
import { setScaffoldManagers } from "./new-project.js";
import {
  initWindowControls,
  syncMaximizeState,
  revealWindow,
} from "./window.js";

const metaEl = document.getElementById("meta");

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
  renderHint();
}

// "ui.hint" is a template with {modifier} and {key} placeholders. The
// modifier is the platform's command key, so it cannot live in the locale
// table. Each placeholder renders as a keycap, the rest as plain text; the
// whole string is the label.
function renderHint() {
  const mac = /Mac|iPhone|iPad/.test(navigator.platform ?? "");
  const values = { modifier: mac ? "⌘" : "Ctrl", key: "O" };
  // The glyph alone is read as "place of interest sign"; the label carries
  // the spoken name instead.
  const spoken = { modifier: mac ? "Command" : "Control", key: "O" };
  const hint = document.querySelector(".hint");
  // Substituting each name with itself keeps the placeholders for the split.
  const template = t("ui.hint", { modifier: "{modifier}", key: "{key}" });
  hint.replaceChildren(
    ...template.split(/(\{modifier\}|\{key\})/).filter(Boolean).map((part) => {
      const name = part.match(/^\{(modifier|key)\}$/)?.[1];
      if (name) {
        const kbd = document.createElement("kbd");
        kbd.className = "keycap";
        kbd.textContent = values[name];
        return kbd;
      }
      return document.createTextNode(part);
    }),
  );
  hint.setAttribute("aria-label", t("ui.hint", spoken));
}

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

document.getElementById("open").addEventListener("click", openDeckDialog);
document.getElementById("empty-open").addEventListener("click", openDeckDialog);
document.getElementById("pack").addEventListener("click", packDist);
document.getElementById("refresh").addEventListener("click", refresh);
document.getElementById("clear-missing").addEventListener("click", clearMissing);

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
    setMessages(info.messages);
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
      .then((managers) => setScaffoldManagers(managers))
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
