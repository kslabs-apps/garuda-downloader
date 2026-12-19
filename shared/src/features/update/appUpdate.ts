// App updates (specs/ui.md, "App updates"). Rust checks, downloads and installs
// (src-tauri/src/appupdate.rs) and owns the state; ks-utility's Updates section and pop-up show
// it (ks-utility typescript/src/updatesSection.ts). This file joins the two.
import { useSyncExternalStore } from "react";
import { showUpdateDialog, type UpdatesDriver, type UpdatesOptions, type UpdatesState } from "ks-utility";
import { api, onUpdateState } from "@/features/downloads/api";
import { t, type TextKey } from "@/lib/i18n";

let state: UpdatesState = { version: "", automatic: false, status: "idle", update: null, progress: null, message: null, rolledBack: null };
const listeners = new Set<() => void>();

function set(next: UpdatesState) {
  state = next;
  for (const f of listeners) f();
}

/** Runs a command that answers with the new state. */
const apply = async (command: Promise<UpdatesState>) => set(await command);

export const updatesDriver: UpdatesDriver = {
  getState: () => state,
  subscribe(listener) {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
  setAutomatic: (on) => apply(api.setUpdateAutomatic(on)),
  checkNow: () => apply(api.checkForUpdate()),
  install: () => apply(api.installUpdate()),
  notNow: () => apply(api.updateNotNow()),
  openNotes: () => api.openUpdateNotes(),
  openStorePage: () => {},
  dismissRolledBack: () => apply(api.dismissRolledBack()),
};

/** The texts, and where the pop-up goes: inside `body`, so a dialog that is open around it keeps
 * counting a click in the pop-up as its own. */
export const updatesOptions = (body: HTMLElement): UpdatesOptions => ({
  t: (key, params) => t(key as TextKey, params),
  document: { createElement: (tag: string) => document.createElement(tag), body } as unknown as UpdatesOptions["document"],
});

/** Something is open over the list: an app dialog, or the update pop-up. */
export const dialogOpen = () => document.querySelector("[role=dialog],[role=alertdialog],dialog[open]") !== null;

let started = false;

/** Once, when the window is drawn: reads the state, and opens the pop-up when the automatic
 * check (off at first) found a newer version and nothing else is open. */
export function startUpdates() {
  if (started) return;
  started = true;
  void (async () => {
    await onUpdateState(set);
    set(await api.updateState());
    if (!(await api.updateOpened())) return;
    if (dialogOpen()) await api.updateLater();
    else showUpdateDialog(updatesDriver, updatesOptions(document.body));
  })().catch(() => {});
}

/** The line after the new version was handed over, while the app closes; null otherwise. */
export function useClosingNote(): string | null {
  const s = useSyncExternalStore(updatesDriver.subscribe, updatesDriver.getState);
  return s.message && !s.message.failure && s.message.key !== "appUpdate.devBuild" ? t(s.message.key as TextKey, s.message.params) : null;
}
