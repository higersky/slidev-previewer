// The settings panel: file association and content language.
import { invoke, t } from "./tauri.js";
import { errorText } from "./dom.js";
import { toast } from "./toast.js";
import { closeMenu, isMenuOpen } from "./menu.js";

const settingsPanel = document.getElementById("settings");
const settingsOpenButton = document.getElementById("settings-open");
const settingsBackButton = document.getElementById("settings-back");
const assocStatus = document.getElementById("assoc-status");
const assocDetail = document.getElementById("assoc-detail");
const assocToggle = document.getElementById("assoc-toggle");
const langSelect = document.getElementById("lang-select");

let associationState = null;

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

export async function openSettings() {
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

export function closeSettings() {
  document.body.classList.remove("settings-open");
  settingsPanel.hidden = true;
  settingsOpenButton.focus();
}

settingsOpenButton.addEventListener("click", openSettings);
settingsBackButton.addEventListener("click", closeSettings);
assocToggle.addEventListener("click", toggleAssociation);
langSelect.addEventListener("change", changeLanguage);

// Escape closes the panel, but only while the row menu is closed: the
// menu owns Escape while open, as the single-file handler did.
document.addEventListener("keydown", (event) => {
  if (isMenuOpen()) return;
  if (event.key === "Escape" && !settingsPanel.hidden) {
    event.preventDefault();
    closeSettings();
  }
});
