// Toasts and the screen-reader announcer. Self-contained: nothing here
// touches the recents list or the backend.
import { t } from "./tauri.js";
import { icon } from "./dom.js";

const toastsEl = document.getElementById("toasts");
const announcerEl = document.getElementById("announcer");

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

export function toast(message, kind = "info", action = null) {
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
