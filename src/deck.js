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
  // Slidev's own controls are English regardless of the viewer's language.
  const TITLE = "Open Presenter Window (Slidev Previewer)";
  // Same green as Slidev's sync control, so the icon stands out from the
  // monochrome buttons around it. These are UnoCSS utilities that Slidev's
  // own SyncControls.vue pulls into every build; if a deck lacks them the
  // svg simply stays `currentColor`.
  const ICON_CLASS = "text-green6 dark:text-green";
  // Carbon `popup` (a second window over the first), not `presentation-file`:
  // Slidev uses that one for its own Play Mode button.
  const ICON =
    `<svg viewBox="0 0 32 32" width="1em" height="1em" fill="currentColor" aria-hidden="true" class="${ICON_CLASS}">` +
    '<path d="M28 4H10a2.006 2.006 0 0 0-2 2v14a2.006 2.006 0 0 0 2 2h18a2.006 2.006 0 0 0 2-2V6a2 2 0 0 0-2-2m0 16H10V6h18Z"></path>' +
    '<path d="M18 26H4V16h2v-2H4a2.006 2.006 0 0 0-2 2v10a2.006 2.006 0 0 0 2 2h14a2.006 2.006 0 0 0 2-2v-2h-2Z"></path>' +
    "</svg>";

  const isPresenterRoute = () => location.pathname.split("/").includes("presenter");

  function isPresenterEnabled() {
    // Slidev registers the `presenter` route only when presenter mode is
    // enabled (client/setup/routes.ts).
    try {
      const router =
        document.querySelector("#app")?.__vue_app__?.config?.globalProperties
          ?.$router;
      if (router) return router.hasRoute("presenter");
    } catch {
      // Unreadable router: assume enabled, as with the Slidev default.
    }
    return true;
  }

  function findNav() {
    // Slidev's bottom-left nav. Slide content may render its own <nav>, so
    // pick the one that holds icon buttons.
    for (const nav of document.querySelectorAll("nav")) {
      const buttons = nav.querySelectorAll("button.slidev-icon-btn");
      if (buttons.length) return { nav, buttons: [...buttons] };
    }
    return null;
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

      if (!isPresenterEnabled()) return;
      const target = findNav();
      if (!target) return;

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

      // Right after Slidev's own presenter button when it is there; else in
      // its slot, which is the first button past the second vertical divider
      // (NavControls.vue: | cursor drawing | Play Presenter …). Failing
      // both, at the end of the nav.
      const own = target.buttons.find((b) => /presenter|演示者|演讲者/i.test(b.title));
      const dividers = target.nav.querySelectorAll(".w-1px");
      const secondDivider = dividers[1];
      const slot =
        secondDivider &&
        target.buttons.find(
          (b) =>
            secondDivider.compareDocumentPosition(b) &
            Node.DOCUMENT_POSITION_FOLLOWING,
        );
      if (own) own.after(button);
      else if (slot) slot.before(button);
      else target.nav.appendChild(button);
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
