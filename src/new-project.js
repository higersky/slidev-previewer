// The "New Slidev project" wizard.
//
// The official scaffold (https://sli.dev/guide/) is an interactive CLI, so
// the wizard collects name / directory / package manager and hands them to a
// terminal window; the terminal owns the remaining prompts.
import { invoke, t } from "./tauri.js";
import { errorText } from "./dom.js";
import { toast } from "./toast.js";

const newProjectDialog = document.getElementById("new-project-dialog");
const newProjectForm = document.getElementById("new-project-form");
const newProjectName = document.getElementById("new-project-name");
const newProjectDir = document.getElementById("new-project-dir");
const newProjectError = document.getElementById("new-project-error");
const newProjectManagers = document.getElementById("new-project-managers");
const newProjectButton = document.getElementById("new-slidev");
let scaffoldManagers = [];

export function setScaffoldManagers(managers) {
  scaffoldManagers = managers ?? [];
  newProjectButton.hidden = scaffoldManagers.length === 0;
}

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
  newProjectButton.focus();
});

newProjectButton.addEventListener("click", openNewProjectDialog);
