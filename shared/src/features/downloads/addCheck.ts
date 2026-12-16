// What the Add dialog says when Enter is pressed on something it cannot use yet (DM-017): every case
// gets a message in the style of the invalid-folder one, never silence. Pure, so it is tested without a window.

/** Characters Windows and macOS refuse in a file name; Rust replaces each with "_". */
export const ILLEGAL_NAME_CHARS = /[<>:"/\\|?*\u0000-\u001f]/;

export function looksLikeUrl(s: string): boolean {
  try {
    const u = new URL(s.trim());
    return u.protocol === "http:" || u.protocol === "https:";
  } catch {
    return false;
  }
}

/** The message key for a link that cannot be added yet, or null when the link is fine (or still being looked up). */
export function linkProblem(url: string): "add.needLink" | "add.notALink" | null {
  const u = url.trim();
  if (u === "") return "add.needLink";
  if (!looksLikeUrl(u)) return "add.notALink";
  return null;
}

export interface Fallbacks {
  /** The name the link gave (from the look-up). */
  linkName: string;
  /** The system Downloads folder. */
  defaultFolder: string;
}

export interface Resolved {
  name: string;
  folder: string;
  /** Notes to show (message keys), one per field that fell back to a default. */
  notes: Array<"add.nameFromLink" | "add.folderDefault">;
}

/** A blank file name takes the link's name and a blank folder takes the Downloads folder, and the dialog says so. */
export function resolveBlanks(name: string, folder: string, fb: Fallbacks): Resolved {
  const notes: Resolved["notes"] = [];
  let n = name.trim();
  let f = folder.trim();
  if (n === "" && fb.linkName.trim() !== "") {
    n = fb.linkName.trim();
    notes.push("add.nameFromLink");
  }
  if (f === "" && fb.defaultFolder.trim() !== "") {
    f = fb.defaultFolder.trim();
    notes.push("add.folderDefault");
  }
  return { name: n, folder: f, notes };
}

/** True when the file name has characters that will be replaced by "_" when it is saved. */
export const hasReplacedChars = (name: string): boolean => ILLEGAL_NAME_CHARS.test(name);
