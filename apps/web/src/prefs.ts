/**
 * Look preferences remembered in this browser's localStorage: whether the sidebar is collapsed, and the
 * colour theme the user picked. The inline script in index.html applies both to `<html>` before the first
 * paint, using the same keys and values; keep the two in step.
 */

export const SIDEBAR_COLLAPSED_KEY = "dacctl.sidebarCollapsed";
export const THEME_KEY = "dacctl.theme";

export type Theme = "light" | "dark";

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
