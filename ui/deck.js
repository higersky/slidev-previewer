// Injected into every deck webview. Adds an "open presenter window" action to
// Slidev's bottom-left navigation without touching Slidev internals.
//
// Failure must be silent: if the menu is missing or the script changes, the
// page keeps working exactly as before.
(() => {
  "use strict";

  const isDeckLocation =
    (location.protocol === "slidev:" && location.hostname === "localhost") ||
    (location.protocol === "https:" && location.hostname === "slidev.localhost");
  if (!isDeckLocation) return;

  const ATTR = "data-slidev-pack-presenter";
  // Replaced with the localized `ui.presenter` message when the script is
  // injected (see create_deck_window); safe static default for raw loads.
  const TITLE = "__PRESENTER_TITLE__";
  const ICON =
    '<svg viewBox="0 0 32 32" width="1em" height="1em" fill="currentColor" aria-hidden="true">' +
    '<path d="M15 10h2v8h-2zm5 4h2v4h-2zm-10-2h2v6h-2z"></path>' +
    '<path d="M25 4h-8V2h-2v2H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h8v6h-4v2h10v-2h-4v-6h8a2 2 0 0 0 2-2V6a2 2 0 0 0-2-2m0 16H7V6h18Z"></path>' +
    "</svg>";

  const isPresenterRoute = () => location.pathname.split("/").includes("presenter");

  function findPresenterButton() {
    return [...document.querySelectorAll("button.slidev-icon-btn")].find((button) =>
      /presenter|演示者|演讲者/i.test(
        `${button.title || ""} ${button.textContent || ""}`,
      ),
    );
  }

  function removeButton() {
    document.querySelector(`[${ATTR}]`)?.remove();
  }

  function ensureButton() {
    try {
      if (!window.__TAURI__?.core?.invoke) return;
      if (isPresenterRoute()) {
        removeButton();
        return;
      }
      if (document.querySelector(`[${ATTR}]`)) return;

      // Only extend Slidev's own presenter control, so decks with presenter
      // disabled keep their normal menu.
      const anchor = findPresenterButton();
      if (!anchor?.parentElement) return;

      const button = document.createElement("button");
      button.type = "button";
      button.className = "slidev-icon-btn";
      button.setAttribute(ATTR, "");
      button.title = TITLE;
      button.setAttribute("aria-label", TITLE);
      button.innerHTML = ICON;
      button.addEventListener("click", async (event) => {
        event.preventDefault();
        event.stopPropagation();
        if (button.disabled || isPresenterRoute()) return;
        button.disabled = true;
        try {
          await window.__TAURI__.core.invoke("open_presenter_for_window");
        } catch {
          // The command is best-effort; never block the deck UI.
        } finally {
          button.disabled = false;
        }
      });

      anchor.after(button);
    } catch {
      // Injection is optional; ignore any DOM/API incompatibility.
    }
  }

  let scheduled = false;
  function schedule() {
    if (scheduled) return;
    scheduled = true;
    setTimeout(() => {
      scheduled = false;
      ensureButton();
    }, 0);
  }

  function start() {
    ensureButton();
    try {
      const observer = new MutationObserver(schedule);
      observer.observe(document.body, { childList: true, subtree: true });
      window.addEventListener("popstate", schedule);
      window.addEventListener("hashchange", schedule);
    } catch {
      // Observation is an enhancement; the initial check already ran.
    }
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", start, { once: true });
  } else {
    start();
  }
})();
