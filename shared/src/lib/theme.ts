// The window's theme: System default, Light or Dark (Settings, Appearance, Theme). ks-utility's
// headless `createThemeStore` keeps the choice and follows the system live; `applyTheme` keeps
// `data-theme` (the palettes in index.css) in step. Rust keeps the saved choice in settings.json
// and sets the window's own theme (title bar) when settings are saved (`set_settings`).
import { useSyncExternalStore } from "react";
import { applyTheme, createThemeStore, type ThemeMode, type ThemeStore } from "ks-utility";
import { api } from "@/features/downloads/api";

let store: ThemeStore | null = null;

/** Starts the theme from the saved choice (any stored text; unknown reads as "system"). */
export function startTheme(stored: unknown): ThemeStore {
  const text = typeof stored === "string" ? stored : null;
  store = createThemeStore({
    load: () => text,
    // Saved at once; the rest of the Settings form still waits for its own Save. A failed save
    // leaves the choice applied for this run only.
    save: (mode) => void api.settings().then((current) => api.saveSettings({ ...current, theme: mode })).catch(() => {}),
  });
  applyTheme(store);
  return store;
}

/** The theme store (started with "system" if `startTheme` has not run). */
export function themeStore(): ThemeStore {
  return store ?? startTheme("system");
}

/** The chosen mode, redrawing when it changes. */
export function useThemeMode(): ThemeMode {
  const s = themeStore();
  return useSyncExternalStore(s.subscribe, s.mode);
}
