// Small DOM and formatting helpers with no dependencies.

// An inline <svg> that references the sprite in index.html.
export function icon(name) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("class", "icon");
  svg.setAttribute("aria-hidden", "true");
  const use = document.createElementNS("http://www.w3.org/2000/svg", "use");
  use.setAttribute("href", `#icon-${name}`);
  svg.append(use);
  return svg;
}

export function formatBytes(bytes) {
  if (!bytes) return "0 B";
  const units = ["B", "KiB", "MiB", "GiB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return unit === 0 ? `${bytes} B` : `${value.toFixed(1)} ${units[unit]}`;
}

export function formatWhen(seconds, locale) {
  if (!seconds) return "";
  const diff = Math.max(0, Date.now() / 1000 - seconds);
  const relative = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  if (diff < 60) return relative.format(0, "second");
  if (diff < 3600) return relative.format(-Math.round(diff / 60), "minute");
  if (diff < 86400) return relative.format(-Math.round(diff / 3600), "hour");
  if (diff < 86400 * 7) return relative.format(-Math.round(diff / 86400), "day");
  return new Date(seconds * 1000).toLocaleDateString(locale, {
    dateStyle: "medium",
  });
}

export function formatAbsolute(seconds, locale) {
  if (!seconds) return "";
  return new Date(seconds * 1000).toLocaleString(locale, {
    dateStyle: "medium",
    timeStyle: "short",
  });
}

export function errorText(error) {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  try {
    return JSON.stringify(error);
  } catch {
    return String(error);
  }
}
