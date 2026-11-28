// Loads the library state and hands it to the renderers.
//
// data.js and the renderer modules import each other: an action in
// recents.js or shares.js calls refresh() after it hits the backend, and
// refresh() renders through those modules. Every edge of that cycle is a
// hoisted function declaration that is only ever called after all modules
// have evaluated, which is well defined for ES modules.
import { invoke } from "./tauri.js";
import { toast } from "./toast.js";
import { errorText } from "./dom.js";
import { closeMenu } from "./menu.js";
import { renderRecents } from "./recents.js";
import { renderShares } from "./shares.js";

export async function refresh() {
  // Give focus back to the trigger before the renderers snapshot it, so a
  // refresh while a menu is open keeps the keyboard user on that row.
  closeMenu({ restoreFocus: true });
  if (!invoke) return;
  try {
    const [recents, shares] = await Promise.all([
      invoke("list_recents"),
      invoke("list_shares"),
    ]);
    renderRecents(recents);
    renderShares(shares);
  } catch (error) {
    toast(errorText(error), "error");
  }
}
