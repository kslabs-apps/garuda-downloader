import { useEffect, useRef, useState } from "react";
import { AlertTriangle, Film, FolderOpen, Loader2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { t } from "@/lib/i18n";
import { api, message } from "./api";
import { formatBytes } from "./format";
import { hasReplacedChars, linkProblem, looksLikeUrl, resolveBlanks } from "./addCheck";
import { allAvailable } from "./playlist";
import { PlaylistPicker } from "./PlaylistPicker";
import { BEST, distinct, offeredLabel, startingQuality, type Quality } from "./quality";
import type { Category, ProbeView } from "./types";

const qualityText = (label: string, size: number | null) =>
  size === null ? t("add.qualityNoSize", { quality: label }) : t("add.qualitySized", { quality: label, size: formatBytes(size) });

/** "Best available · 1080p, about 1.2 GB" */
function bestText(probe: ProbeView): string {
  const best = t("add.qualityBest");
  const top = probe.qualities.find((q: Quality) => q.height === probe.bestHeight);
  const label = top ? `${best} · ${offeredLabel(top)}` : best;
  const size = top ? (top.size ?? null) : probe.size;
  return qualityText(label, size);
}

const categoryLabel = (c: Category) => t(`category.${c}`);

interface Props {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onAdded: (id: number) => void;
  /** A link to start with (dropped on the window); the clipboard is not read then. */
  initialUrl?: string | null;
  /** The quality picked on the video, when the extension asked for this dialog. */
  initialHeight?: number | null;
}

export function AddDownloadDialog({ open, onOpenChange, onAdded, initialUrl, initialHeight }: Props) {
  const [url, setUrl] = useState("");
  const [probe, setProbe] = useState<ProbeView | null>(null);
  const [probing, setProbing] = useState(false);
  const [name, setName] = useState("");
  /** The user typed the name: a new link does not replace it (only a name the app filled in is replaced). */
  const [nameTyped, setNameTyped] = useState(false);
  const [folder, setFolder] = useState("");
  /** The user typed or chose a folder: the category's folder no longer replaces it. */
  const [folderChosen, setFolderChosen] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** Raised by a button or Enter after a failed look-up: the link is looked up again, and says so (DM-021). */
  const [retry, setRetry] = useState(0);
  /** Plain notes (not errors): a field was empty and took its default (DM-017), each with the field it belongs to. */
  const [notes, setNotes] = useState<{ text: string; field: "name" | "folder" | null }[]>([]);
  /** Playlist links: the ticked entries (by position) and the number prefix. */
  const [ticked, setTicked] = useState<Set<number>>(new Set());
  const [numbered, setNumbered] = useState(true);
  /** A single video's chosen height; BEST for the best available. */
  const [quality, setQuality] = useState(BEST);
  const probeFor = useRef("");
  const retryNow = useRef(false);
  const nameTypedNow = useRef(false);
  nameTypedNow.current = nameTyped;
  const urlInput = useRef<HTMLInputElement>(null);

  // Fresh dialog each time. The folder starts as the system Downloads folder and becomes
  // the category's folder (Settings) once the link is looked up, unless the user chose one.
  useEffect(() => {
    if (!open) return;
    setUrl(initialUrl ?? "");
    setProbe(null);
    setName("");
    setNameTyped(false);
    setNotes([]);
    setError(null);
    setBusy(false);
    setFolderChosen(false);
    setNumbered(true);
    api.defaultFolder().then((d) => setFolder(d), () => {});
    if (initialUrl) return;
    // A web link on the clipboard fills the field, selected so typing replaces it. Rust
    // reads the clipboard only now and passes it on only when it is exactly one link.
    api.clipboardLink().then(
      (link) => {
        if (!link) return;
        setUrl((u) => (u === "" ? link : u));
        requestAnimationFrame(() => urlInput.current?.select());
      },
      () => {},
    );
  }, [open, initialUrl]);

  useEffect(() => {
    if (!probe || folderChosen) return;
    api.categoryFolder(probe.category).then((f) => f && setFolder(f), () => {});
  }, [probe, folderChosen]);

  const choose = async () => {
    try {
      const picked = await api.pickFolder(t("chooseFolder"), folder || null);
      if (picked) {
        setFolder(picked);
        setFolderChosen(true);
      }
    } catch (e) {
      showError(message(e));
    }
  };

  // Looks the link up shortly after it stops changing.
  useEffect(() => {
    const u = url.trim();
    setProbe(null);
    // The previous link's name must not stay in the field (DM-017), but a name typed by hand does.
    // An emptied link clears the name too; there is nothing for it to belong to.
    if (!nameTyped || u === "") {
      setName("");
      setNameTyped(false);
    }
    setNotes([]);
    setError(null);
    if (!looksLikeUrl(u)) {
      setProbing(false);
      return;
    }
    setProbing(true);
    probeFor.current = u;
    // The link the dialog was opened with is looked up at once; a typed one when it settles.
    const wait = u === initialUrl || retryNow.current ? 0 : 400;
    retryNow.current = false;
    const timer = setTimeout(() => {
      api.probe(u).then(
        (p) => {
          if (probeFor.current !== u) return;
          setProbe(p);
          if (!nameTypedNow.current) setName(p.name);
          setQuality(startingQuality(initialHeight, distinct(p.qualities)));
          setTicked(p.playlist ? allAvailable(p.playlist.entries) : new Set());
          setProbing(false);
        },
        (e) => {
          if (probeFor.current !== u) return;
          showError(message(e));
          setProbing(false);
        },
      );
    }, wait);
    return () => clearTimeout(timer);
  }, [url, initialUrl, initialHeight, retry]);

  /** One message at a time: an error replaces the notes, and notes replace the error (DM-017). */
  const showError = (text: string) => {
    setNotes([]);
    setError(text);
  };

  const add = async (start: boolean) => {
    setBusy(true);
    setError(null);
    setNotes([]);
    try {
      if (probe?.playlist) {
        const picks = probe.playlist.entries.filter((e) => ticked.has(e.index)).map((e) => ({ index: e.index, url: e.url }));
        await api.addPlaylist(url.trim(), folder, picks, numbered, true);
      } else {
        const r = await api.add(url.trim(), name, folder, start, quality === BEST ? null : quality);
        onAdded(r.id);
      }
      onOpenChange(false);
    } catch (e) {
      showError(message(e));
    } finally {
      setBusy(false);
    }
  };

  /**
   * Enter and both buttons: adds when everything is filled in; otherwise says what is missing, or fills the
   * default in and says so. The buttons are never greyed out for a blank field: they answer like Enter (DM-017).
   */
  const attempt = async (start: boolean) => {
    if (busy) return;
    setNotes([]);
    setError(null);
    const problem = linkProblem(url);
    if (problem) {
      showError(t(problem));
      return;
    }
    if (probing) {
      showError(t("add.checking"));
      return;
    }
    if (!probe) {
      // The look-up failed earlier and its message was just cleared: look again, so the answer (or the same error) shows (DM-021).
      retryNow.current = true;
      setRetry((n) => n + 1);
      return;
    }
    if (probe.playlist && ticked.size === 0) {
      showError(t("add.tickOne"));
      return;
    }
    if (!probe.playlist && (name.trim() === "" || folder.trim() === "")) {
      const fallback = await api.defaultFolder().catch(() => "");
      const r = resolveBlanks(name, folder, { linkName: probe.name, defaultFolder: fallback });
      if (r.notes.length === 0) return;
      setName(r.name);
      setFolder(r.folder);
      setNotes(r.notes.map((k) => ({ text: t(k), field: k.toLowerCase().includes("name") ? "name" : "folder" })));
      return;
    }
    if (probe.playlist && folder.trim() === "") {
      const fallback = await api.defaultFolder().catch(() => "");
      if (fallback.trim() === "") return;
      setFolder(fallback);
      setNotes([{ text: t("add.folderDefault"), field: "folder" }]);
      return;
    }
    void add(start);
  };

  const playlist = probe?.playlist ?? null;
  const video = probe?.kind === "video" && !playlist;
  /** The chosen quality's estimated size. */
  const size = !probe ? null : quality === BEST ? probe.size : (probe.qualities.find((q) => q.height === quality)?.size ?? null);

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        // Fits the window at every size and scale: taller than the window, it scrolls inside (DM-017).
        className={`max-h-[calc(100dvh-2rem)] overflow-y-auto ${playlist ? "sm:max-w-2xl" : "sm:max-w-lg"}`}
        // A click or a focus move outside never closes it: what was filled in or typed
        // would be lost. Only Close, Esc and the download buttons do.
        onInteractOutside={(e) => e.preventDefault()}
      >
        <DialogHeader>
          <DialogTitle>{t("add.title")}</DialogTitle>
          <DialogDescription>{t("add.description")}</DialogDescription>
        </DialogHeader>
        <form
          className="grid gap-4"
          // Enter presses Download wherever the focus is, except on a button (which then does its own thing). A tick box
          // does not submit by itself in every web view, which left Enter dead in the playlist list (DM-019).
          onKeyDown={(e) => {
            const target = e.target as HTMLElement;
            if (e.key !== "Enter" || e.nativeEvent.isComposing) return;
            if (target instanceof HTMLButtonElement || target instanceof HTMLSelectElement || target instanceof HTMLTextAreaElement || target instanceof HTMLAnchorElement) return;
            e.preventDefault();
            void attempt(true);
          }}
          onSubmit={(e) => {
            e.preventDefault();
            void attempt(true);
          }}
        >
          <div className="grid gap-2">
            <Label htmlFor="add-url">{t("details.link")}</Label>
            <Input
              id="add-url"
              ref={urlInput}
              autoFocus
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              placeholder="https://"
              spellCheck={false}
              autoComplete="off"
            />
          </div>

          <div aria-live="polite" className="min-h-5 text-sm">
            {probing && (
              <span className="flex items-center gap-2 text-muted-foreground">
                <Loader2 className="size-4 animate-spin motion-reduce:animate-none" aria-hidden /> {t("add.checking")}
              </span>
            )}
            {probe && video && (
              <dl className="grid grid-cols-[6rem_1fr] gap-x-3 gap-y-1">
                <dt className="text-muted-foreground">{t("category.video")}</dt>
                <dd className="flex items-center gap-1.5">
                  <Film className="size-4 shrink-0" aria-hidden />
                  <select
                    aria-label={t("add.quality")}
                    className="h-8 min-w-0 flex-1 rounded-lg border border-input bg-background px-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
                    value={quality}
                    onChange={(e) => setQuality(Number(e.target.value))}
                  >
                    <option value={BEST}>{bestText(probe)}</option>
                    {distinct(probe.qualities).map((q) => (
                      <option key={q.height} value={q.height}>
                        {qualityText(offeredLabel(q), q.size)}
                      </option>
                    ))}
                  </select>
                </dd>
                <dt className="text-muted-foreground">{t("list.size")}</dt>
                <dd className="tabular-nums">{size === null ? t("common.unknown") : t("add.about", { size: formatBytes(size) })}</dd>
              </dl>
            )}
            {probe && !video && (
              <dl className="grid grid-cols-[6rem_1fr] gap-x-3 gap-y-1">
                <dt className="text-muted-foreground">{t("list.size")}</dt>
                <dd className="tabular-nums">{formatBytes(probe.size)}</dd>
                <dt className="text-muted-foreground">{t("add.category")}</dt>
                <dd>{categoryLabel(probe.category)}</dd>
                <dt className="text-muted-foreground">{t("common.pause")}</dt>
                <dd>{probe.resumable ? t("add.canPause") : t("add.notPossible")}</dd>
              </dl>
            )}
          </div>

          {playlist && <PlaylistPicker url={url.trim()} playlist={playlist} ticked={ticked} onTicked={setTicked} />}

          {probe && !probe.resumable && (
            <p role="note" className="flex gap-2 rounded-lg border border-amber-500/40 bg-amber-500/10 p-3 text-sm">
              <AlertTriangle className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400" aria-hidden />
              <span>
                <strong>{t("add.noResumeTitle")}</strong> {t("add.noResume")}
              </span>
            </p>
          )}

          {playlist ? (
            <label className="flex items-center gap-2 text-sm">
              <input type="checkbox" className="size-4 accent-primary" checked={numbered} onChange={(e) => setNumbered(e.target.checked)} />
              {t("playlist.number")}
            </label>
          ) : (
            <div className="grid gap-2">
              <Label htmlFor="add-name">{t("add.fileName")}</Label>
              <Input id="add-name" value={name} onChange={(e) => {
                  setName(e.target.value);
                  setNameTyped(e.target.value !== "");
                  setNotes((n) => n.filter((x) => x.field !== "name"));
                }}
                disabled={!probe} spellCheck={false} />
              {hasReplacedChars(name) && (
                <p role="status" className="text-sm text-muted-foreground">
                  {t("add.namesReplaced")}
                </p>
              )}
            </div>
          )}
          <div className="grid gap-2">
            <Label htmlFor="add-folder">{t("add.saveIn")}</Label>
            <div className="flex gap-2">
              <Input
                id="add-folder"
                value={folder}
                onChange={(e) => {
                  setFolder(e.target.value);
                  setFolderChosen(true);
                  setNotes((n) => n.filter((x) => x.field !== "folder"));
                }}
                spellCheck={false}
              />
              <Button type="button" variant="outline" onClick={() => void choose()}>
                <FolderOpen aria-hidden /> {t("common.choose")}
              </Button>
            </div>
            <p className="text-xs text-muted-foreground">
              {playlist ? t("playlist.folderNote", { name }) : t("add.noOverwrite")}
            </p>
          </div>

          {notes.length > 0 && (
            <p role="status" className="text-sm text-muted-foreground">
              {notes.map((n) => n.text).join(" ")}
            </p>
          )}

          {error && (
            <p role="alert" className="text-sm text-destructive">
              {error}
            </p>
          )}

          <DialogFooter>
            {playlist ? (
              <Button type="submit" disabled={busy}>
                {t("playlist.download", { count: ticked.size })}
              </Button>
            ) : video ? (
              <Button type="submit" disabled={busy}>
                {t("add.download")}
              </Button>
            ) : (
              <>
                <Button type="button" variant="outline" disabled={busy} onClick={() => void attempt(false)}>
                  {t("add.later")}
                </Button>
                <Button type="submit" disabled={busy}>
                  {t("add.now")}
                </Button>
              </>
            )}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
