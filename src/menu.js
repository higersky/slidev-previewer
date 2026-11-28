// The row action menu and its keyboard / outside-click dismissal.
import { t } from "./tauri.js";
import { icon } from "./dom.js";
import {
  bundleDeck,
  openDeck,
  openPresenter,
  removeRecent,
} from "./recents.js";
import { shareDeck } from "./shares.js";

const menuEl = document.getElementById("menu");
let menuTrigger = null;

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

export function isMenuOpenOn(trigger) {
  return !menuEl.hidden && menuTrigger === trigger;
}

export function isMenuOpen() {
  return !menuEl.hidden;
}

export function openMenu(trigger, item) {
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
    menuItem("bundle", t("ui.bundle"), !item.exists, () => {
      closeMenu({ restoreFocus: true });
      bundleDeck(item.path);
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

export function closeMenu({ restoreFocus = false } = {}) {
  if (menuEl.hidden) return;
  menuEl.hidden = true;
  if (menuTrigger) {
    menuTrigger.setAttribute("aria-expanded", "false");
    if (restoreFocus) menuTrigger.focus();
  }
  menuTrigger = null;
}

document.addEventListener("pointerdown", (event) => {
  if (menuEl.hidden) return;
  if (menuEl.contains(event.target) || menuTrigger?.contains(event.target)) {
    return;
  }
  closeMenu();
});

// Escape closes and returns focus to the trigger; the arrow keys move
// between enabled items, wrapping at both ends.
document.addEventListener("keydown", (event) => {
  if (menuEl.hidden) return;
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
