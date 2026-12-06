/**
 * Look preferences remembered in this browser's localStorage: whether the sidebar is collapsed, the colour
 * theme and the language the user picked, and which sections of the device list are open. The inline
 * script in index.html applies the first three to `<html>` before the first paint, using the same keys,
 * values and default language; keep the two in step. The device list applies the sections' state as it
 * builds itself, before it is shown.
 */

export const SIDEBAR_COLLAPSED_KEY = "dacctl.sidebarCollapsed";
export const THEME_KEY = "dacctl.theme";
export const LANG_KEY = "dacctl.lang";

export type Theme = "light" | "dark";

/** The languages of the web app. */
export type Lang = "en" | "ko";

/** The device list's sections that can be collapsed. */
export type ListSection = "unverified" | "unsupported";

/** Where each section's state is stored, and whether it is open by default. */
export const LIST_SECTIONS: Readonly<Record<ListSection, { key: string; open: boolean }>> = {
  unverified: { key: "dacctl.unverifiedOpen", open: true },
  unsupported: { key: "dacctl.unsupportedOpen", open: false },
};

type Store = Pick<Storage, "getItem" | "setItem">;

/** Whether the sidebar was left collapsed. Expanded by default. */
export function loadSidebarCollapsed(store: Store): boolean {
  return store.getItem(SIDEBAR_COLLAPSED_KEY) === "1";
}

export function saveSidebarCollapsed(store: Store, collapsed: boolean): void {
  store.setItem(SIDEBAR_COLLAPSED_KEY, collapsed ? "1" : "0");
}

/** The theme the user picked, or `null` to follow the system's. */
export function loadTheme(store: Store): Theme | null {
  const value = store.getItem(THEME_KEY);
  return value === "light" || value === "dark" ? value : null;
}

export function saveTheme(store: Store, theme: Theme): void {
  store.setItem(THEME_KEY, theme);
}

export function otherTheme(theme: Theme): Theme {
  return theme === "dark" ? "light" : "dark";
}

/** The language the user picked, or `null` to follow the browser's (`preferredLang`). */
export function loadLang(store: Store): Lang | null {
  const value = store.getItem(LANG_KEY);
  return value === "en" || value === "ko" ? value : null;
}

export function saveLang(store: Store, lang: Lang): void {
  store.setItem(LANG_KEY, lang);
}

export function otherLang(lang: Lang): Lang {
  return lang === "ko" ? "en" : "ko";
}

/**
 * The language to show when none was picked, from the browser's preferred languages in order
 * (`navigator.languages`, or `[navigator.language]`): the first one that is Korean or English, else
 * English.
 */
export function preferredLang(languages: readonly string[]): Lang {
  for (const language of languages) {
    const base = language.toLowerCase().split("-")[0];
    if (base === "ko" || base === "en") return base;
  }
  return "en";
}

/** Whether a section of the device list was left open, else its default. */
export function loadSectionOpen(store: Store, section: ListSection): boolean {
  const { key, open } = LIST_SECTIONS[section];
  const value = store.getItem(key);
  return value === "1" ? true : value === "0" ? false : open;
}

export function saveSectionOpen(store: Store, section: ListSection, open: boolean): void {
  store.setItem(LIST_SECTIONS[section].key, open ? "1" : "0");
}
