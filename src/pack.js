// The "Pack Slidev project" dialog.
//
// Takes a folder, detects whether it is a Slidev project (slides.md) or an
// already-built dist (index.html), and packs it into one `.slidevdeck` or a
// portable `.exe`. A project is built first (`<manager> run build`) with the
// build output streamed into the dialog, because the point of packing a
// project rather than a dist is not having to run the build by hand.
//
// Folders also arrive by drag and drop; either way they land here first, so
// the format is a choice and a build never starts unseen.
import { invoke, listen, t } from "./tauri.js";
import { errorText } from "./dom.js";
import { toast } from "./toast.js";
import { refresh } from "./data.js";
import { openDeck } from "./recents.js";

const dialog = document.getElementById("pack-dialog");
const form = document.getElementById("pack-form");
const pathInput = document.getElementById("pack-path");
const kindEl = document.getElementById("pack-kind");
const hintEl = document.getElementById("pack-source-hint");
const formatsEl = document.getElementById("pack-formats");
const logEl = document.getElementById("pack-log");
const errorEl = document.getElementById("pack-error");
const submitEl = document.getElementById("pack-submit");
const cancelButton = document.getElementById("pack-cancel");
const packButton = document.getElementById("pack");

/** `source` is the backend's classification; `null` until a folder is
 * classified, `{ invalid: true }` when it was rejected. */
let source = null;

function setError(message) {
  errorEl.textContent = message ?? "";
  errorEl.hidden = !message;
}

function setBusy(value) {
  for (const control of [pathInput, ...form.querySelectorAll("button"), ...formatsEl.querySelectorAll("input")]) {
    control.disabled = value;
  }
  // Cancel stays usable while a build runs; closing the dialog stops the
  // build (see `onClose` in pack()).
  cancelButton.disabled = false;
}

function renderFormats() {
  formatsEl.replaceChildren();
  for (const [value, key] of [
    ["deck", "ui.pack_format_deck"],
    ["exe", "ui.pack_format_exe"],
  ]) {
    const label = document.createElement("label");
    label.className = "manager-choice";
    const radio = document.createElement("input");
    radio.type = "radio";
    radio.name = "pack-format";
    radio.value = value;
    radio.checked = value === "deck";
    label.append(radio, document.createTextNode(t(key)));
    formatsEl.append(label);
  }
}

function renderKind() {
  kindEl.hidden = false;
  hintEl.hidden = true;
  kindEl.dataset.kind = source.invalid ? "invalid" : source.kind;
  if (source.invalid) {
    kindEl.textContent = t("ui.pack_kind_invalid");
    return;
  }
  if (source.kind === "dist") {
    kindEl.textContent = t("ui.pack_kind_dist");
    return;
  }
  kindEl.textContent = t(
    source.built ? "ui.pack_kind_project_built" : "ui.pack_kind_project",
    { manager: source.manager },
  );
}

function renderLog(lines) {
  logEl.hidden = lines.length === 0;
  logEl.textContent = lines.join("\n");
  logEl.scrollTop = logEl.scrollHeight;
}

/** Classify `path` (or clear the dialog when empty) and re-render. */
async function classify(path) {
  source = null;
  kindEl.hidden = true;
  hintEl.hidden = false;
  setError();
  renderLog([]);
  if (!path) return;
  try {
    source = await invoke("detect_source", { path });
  } catch (error) {
    // `NotSlidev` comes back as the rejection payload.
    source = { invalid: true, path: error?.path ?? path };
  }
  renderKind();
}

export function openPackDialog(path = "") {
  pathInput.value = path;
  setError();
  renderLog([]);
  renderFormats();
  // Always open in a usable state: a previous pack that was cancelled may
  // still be unwinding in the background.
  setBusy(false);
  if (!dialog.open) dialog.showModal();
  classify(path);
}

async function handleDroppedDirectory(path) {
  openPackDialog(path);
}

async function pickOutput(src, format) {
  const output = await invoke("pick_pack_output", {
    exe: format === "exe",
    source: src,
  });
  return output || null;
}

async function pack(src, format) {
  setBusy(true);
  setError();
  renderLog([]);
  const lines = [];
  let unlisten = () => {};
  // Closing the dialog mid-pack cancels: the backend is told to stop and
  // whatever it still emits is dropped, so the next open starts clean.
  let cancelled = false;
  const onClose = () => {
    cancelled = true;
    invoke("cancel_pack").catch(() => {});
    unlisten();
  };
  dialog.addEventListener("close", onClose);
  try {
    const output = await pickOutput(src, format);
    if (!output || cancelled) return;
    unlisten = await listen("pack-build-line", ({ payload }) => {
      if (cancelled) return;
      lines.push(payload.line);
      renderLog(lines);
    });
    const result = await invoke("pack_source", { source: src, output });
    if (cancelled) return;
    // Detach first: `close()` below must not be read as a cancel.
    dialog.removeEventListener("close", onClose);
    dialog.close();
    await refresh();
    // A portable .exe is not a deck; there is nothing to preview.
    const preview = result.is_exe
      ? null
      : { label: t("ui.preview"), run: () => openDeck(result.output) };
    toast(
      t(result.is_exe ? "ui.bundled" : "ui.packed", {
        path: result.output,
        size: formatBytes(result.archive_bytes),
      }),
      "ok",
      preview,
    );
  } catch (error) {
    if (!cancelled) setError(errorText(error));
  } finally {
    dialog.removeEventListener("close", onClose);
    unlisten();
    setBusy(false);
    // A cancelled pack leaves the log half-filled; clear it so the next
    // open does not start by showing a stale build.
    if (cancelled) renderLog([]);
  }
}

function formatBytes(bytes) {
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

form.addEventListener("submit", (event) => {
  event.preventDefault();
  if (!source || source.invalid) {
    setError(t("ui.pack_kind_invalid"));
    return;
  }
  pack(source, formatsEl.querySelector("input:checked")?.value ?? "deck");
});

pathInput.addEventListener("change", () => classify(pathInput.value.trim()));

document.getElementById("pack-browse").addEventListener("click", async () => {
  try {
    const dir = await invoke("pick_project_dir");
    if (dir) {
      pathInput.value = dir;
      classify(dir);
    }
  } catch {
    // The picker just did not produce a folder.
  }
});

cancelButton.addEventListener("click", () => dialog.close());

// A click on the backdrop reports the <dialog> itself as the target, but so
// does a click on the card's own padding; only a point outside the card's
// box is the backdrop.
dialog.addEventListener("click", (event) => {
  const box = dialog.getBoundingClientRect();
  const outside =
    event.clientX < box.left ||
    event.clientX > box.right ||
    event.clientY < box.top ||
    event.clientY > box.bottom;
  // A build in progress is not dismissed by a stray click beside the
  // card; Cancel is the deliberate way out.
  if (outside && !submitEl.disabled) dialog.close();
});

// Escape is a stray dismissal too while building.
dialog.addEventListener("cancel", (event) => {
  if (submitEl.disabled) event.preventDefault();
});

dialog.addEventListener("close", () => {
  packButton.focus();
});

packButton.addEventListener("click", () => openPackDialog());

export function initPackDrop() {
  listen("pack-drop", ({ payload }) => handleDroppedDirectory(payload));
}
