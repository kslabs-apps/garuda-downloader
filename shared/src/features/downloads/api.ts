import type { UpdatesState } from "ks-utility";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { isMsg, msgText, t } from "@/lib/i18n";
import type { Active, AddRequest, Category, DownloadRecord, ProbeView, Queue, Tick } from "./types";

export type ComponentUpdate =
  | { result: "upToDate"; version: string }
  | { result: "updated"; from: string; to: string };

/** Rust's `settings::Settings`. Speed limit in bytes per second. */
export interface Settings {
  maxActive: number;
  totalConnections: number;
  perDownload: number;
  speedLimit: number | null;
  folders: Record<Category, string | null>;
  preferMp4: boolean;
  /** "system", "en" or "hi". */
  language: string;
  /** "system" (the starting value), "light" or "dark". */
  theme: string;
  /** The first-run notice was accepted. */
  noticeSeen: boolean;
  /** Add download fills in a link from the clipboard (on by default). */
  clipboardPrefill: boolean;
  /** The computer does not go to idle sleep while downloads run (on by default). */
  keepAwake: boolean;
  /** A notification when a download finishes or fails while the window is not in front. */
  notify: boolean;
  /** Keep the rolling 15-day local fault journal (on by default). */
  ledgerEnabled?: boolean;
}

export type OfflineNoteKind = "bug" | "ux_polish" | "idea";

export interface LedgerSettings {
  enabled: boolean;
  retentionDays: number;
  openNoteCount: number;
}

export interface SubmittedNote {
  id: string;
  kind: OfflineNoteKind;
  status: "open" | "harvested";
  timestamp: number;
  openNoteCount: number;
}

/** A leftover download file or temp folder found by the last scan. */
export interface LeftoverItem {
  path: string;
  /** A video temp folder, a `.ksdownload` file, or an empty reservation file. */
  what: "folder" | "part" | "reservation";
  size: number;
}

// Every command that acts on a download takes its id; Rust looks up the path.
export const api = {
  list: () => invoke<DownloadRecord[]>("list_downloads"),
  defaultFolder: () => invoke<string>("default_folder"),
  /** The clipboard's text, only when it is exactly one web link (checked in Rust). */
  clipboardLink: () => invoke<string | null>("clipboard_link"),
  acceptNotice: () => invoke<void>("accept_notice"),
  probe: (url: string) => invoke<ProbeView>("probe_url", { url }),
  /** `height`: a video at that quality; null for the best available. */
  add: (url: string, name: string, folder: string, start: boolean, height: number | null = null) =>
    invoke<DownloadRecord>("add_download", { url, name, folder, start, height }),
  /** The Add dialog the extension asked for, once. */
  takeAddRequest: () => invoke<AddRequest | null>("take_add_request"),
  /** Adds the ticked entries (position and link, both checked in Rust); returns how many. */
  addPlaylist: (url: string, folder: string, picks: { index: number; url: string }[], number: boolean, start: boolean) =>
    invoke<number>("add_playlist", { url, folder, picks, number, start }),
  resumePlaylist: (playlist: number) => invoke<number>("resume_playlist", { playlist }),
  pausePlaylist: (playlist: number) => invoke<number>("pause_playlist", { playlist }),
  /** A playlist entry's thumbnail as image bytes, fetched by Rust. */
  thumbnail: (url: string, index: number) => invoke<ArrayBuffer>("playlist_thumbnail", { url, index }),
  resume: (id: number) => invoke<void>("resume_download", { id }),
  pause: (id: number) => invoke<void>("pause_download", { id }),
  remove: (id: number, deleteFile: boolean) => invoke<void>("delete_download", { id, deleteFile }),
  clearAll: () => invoke<void>("clear_all"),
  openFile: (id: number) => invoke<void>("open_file", { id }),
  openFolder: (id: number) => invoke<void>("open_folder", { id }),
  active: () => invoke<Active>("active_downloads"),
  updateVideoComponent: () => invoke<ComponentUpdate>("update_video_component"),
  settings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("set_settings", { settings }),
  categoryFolder: (category: Category) => invoke<string | null>("category_folder", { category }),
  pickFolder: (prompt: string, start: string | null) => invoke<string | null>("pick_folder", { prompt, start }),
  queues: () => invoke<Queue[]>("list_queues"),
  createQueue: (name: string) => invoke<Queue>("create_queue", { name }),
  renameQueue: (id: number, name: string) => invoke<void>("rename_queue", { id, name }),
  deleteQueue: (id: number) => invoke<void>("delete_queue", { id }),
  moveToQueue: (id: number, queue: number | null) => invoke<void>("move_to_queue", { id, queue }),
  startQueue: (queue: number | null) => invoke<void>("start_queue", { queue }),
  stopQueue: (queue: number | null) => invoke<number>("stop_queue", { queue }),
  leftovers: (rescan: boolean) => invoke<LeftoverItem[]>("leftover_files", { rescan }),
  /** Removes the ticked items of the last scan; each is re-checked first. */
  removeLeftovers: (paths: string[]) => invoke<[number, number]>("remove_leftover_files", { paths }),
  quit: () => invoke<void>("quit"),
  /** Opens the app's help (its README on GitHub) in the browser. */
  openHelp: () => invoke<void>("open_help"),
  /** A system notification; nothing when switched off in Settings. */
  notify: (title: string, body: string) => invoke<void>("notify", { title, body }),
  /** App updates (Rust's appupdate.rs); most answer with the new state. */
  updateState: () => invoke<UpdatesState>("update_state"),
  /** The window is drawn; true when the update pop-up should open now. */
  updateOpened: () => invoke<boolean>("update_opened"),
  /** The pop-up waits for the next start. */
  updateLater: () => invoke<void>("update_later"),
  setUpdateAutomatic: (on: boolean) => invoke<UpdatesState>("set_update_automatic", { on }),
  checkForUpdate: () => invoke<UpdatesState>("check_for_update"),
  /** Downloads the update found, checks it and installs or opens it; the app then quits. */
  installUpdate: () => invoke<UpdatesState>("install_update"),
  updateNotNow: () => invoke<UpdatesState>("update_not_now"),
  openUpdateNotes: () => invoke<void>("open_update_notes"),
  dismissRolledBack: () => invoke<UpdatesState>("dismiss_rolled_back"),
  /** Offline issue ledger (Spec 96 §2): local-only 15-day fault journal and user notes. */
  ledgerSettings: () => invoke<LedgerSettings>("get_ledger_settings"),
  setLedgerEnabled: (enabled: boolean) => invoke<LedgerSettings>("set_ledger_enabled", { enabled }),
  submitOfflineNote: (kind: OfflineNoteKind, screenId: string, text: string) =>
    invoke<SubmittedNote>("submit_offline_note", { kind, screenId, text }),
};

export function onUpdateState(f: (s: UpdatesState) => void): Promise<UnlistenFn> {
  return listen<UpdatesState>("update:state", (e) => f(e.payload));
}

export function onChanged(f: (r: DownloadRecord) => void): Promise<UnlistenFn> {
  return listen<DownloadRecord>("downloads:changed", (e) => f(e.payload));
}

export function onRemoved(f: (id: number) => void): Promise<UnlistenFn> {
  return listen<number>("downloads:removed", (e) => f(e.payload));
}

export function onProgress(f: (ticks: Tick[]) => void): Promise<UnlistenFn> {
  return listen<Tick[]>("downloads:progress", (e) => f(e.payload));
}

export function onQueues(f: (q: Queue[]) => void): Promise<UnlistenFn> {
  return listen<Queue[]>("queues:changed", (e) => f(e.payload));
}

export function onAddRequested(f: () => void): Promise<UnlistenFn> {
  return listen("add:requested", () => f());
}

export function onQuitRequested(f: (a: Active) => void): Promise<UnlistenFn> {
  return listen<Active>("app:quit-requested", (e) => f(e.payload));
}

/** Rust commands reject with a message code and parameters, shown in the interface
 * language. Anything else (a browser error) falls back to the shared "went wrong" text. */
export function message(e: unknown): string {
  if (isMsg(e)) return msgText(e);
  return t("common.error.generic");
}
