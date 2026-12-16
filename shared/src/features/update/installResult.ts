// What Rust's `install_update` answers (src-tauri/src/appupdate.rs `Opened`) and what the shared
// update store and the window do with it. Kept apart from appUpdate.ts, and free of imports, so
// tests can load it (Node does not run TypeScript from node_modules).

/** Rust's `appupdate::Opened`. */
export type InstallResult = { result: "windows" | "macCloses" | "installing" | "refused" };

/** The shared store's own word for it (`Opened` in ks-utility's appUpdate.ts). */
export function storeResult(r: InstallResult): "windows" | "macos-closes" | "installing" | "refused" {
  switch (r.result) {
    case "windows":
      return "windows";
    case "macCloses":
      return "macos-closes";
    default:
      return r.result;
  }
}

/** When the window quits (after the app's own clean-up, `quit`), in milliseconds from now; `null`
 * when it stays open (a refused update changes nothing). */
export function quitDelay(opened: ReturnType<typeof storeResult>, after: { mac: number; install: number }): number | null {
  switch (opened) {
    case "windows":
      return 0;
    case "macos-closes":
      return after.mac;
    case "installing":
      return after.install;
    default:
      return null;
  }
}
