// The Tauri bridge: the invoke handle, the current window, and the locale
// table the backend negotiates. Everything that talks to Rust or to a
// message key goes through here.

export const invoke = window.__TAURI__?.core?.invoke;
export const listen = window.__TAURI__?.event?.listen;
export const appWindow = window.__TAURI__?.window?.getCurrentWindow?.();

// Set once from `app_info` during init; `t()` falls back to the key itself
// until then, which is what the no-Tauri path renders.
const state = { messages: {} };

export function setMessages(messages) {
  state.messages = messages ?? {};
}

export function locale() {
  return state.messages["ui.locale"];
}

// `{name}` placeholders; an unknown placeholder is left as written so a
// missing argument is visible rather than silently blank.
export function t(key, args = {}) {
  const template = state.messages[key] ?? key;
  return template.replace(/\{(\w+)\}/g, (match, name) =>
    Object.prototype.hasOwnProperty.call(args, name)
      ? String(args[name])
      : match,
  );
}

// The library window's own messages, as the backend selected them.
export const messages = state;
