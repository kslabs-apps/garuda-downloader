import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { ArrowDown, ArrowUp, Ban, Check, ChevronDown, ChevronRight, Clock, Copy, ExternalLink, FolderOpen, ListVideo, Pause, Play, Trash2 } from "lucide-react";
import { Progress } from "@/components/ui/progress";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuSub,
  ContextMenuSubContent,
  ContextMenuSubTrigger,
  ContextMenuTrigger,
} from "@/components/ui/context-menu";
import { cn } from "@/lib/utils";
import { msgText, t } from "@/lib/i18n";
import { cannotPauseText, type Download, type Queue, type Status, canPause, canResume, cannotPause, isMkvVideo, mediaOf } from "./types";
import { formatBytes, formatDate, formatSpeed, formatTimeLeft } from "./format";
import { groupRows } from "./playlist";
import { visibleRange } from "./windowing";
import { compareValues, orderSignature, revealSelection } from "./order";
import { pictureLines, qualityLabel } from "./quality";

type SortKey = "name" | "size" | "quality" | "status" | "speed" | "timeLeft" | "addedAt";

// Functions, not constants: the labels are looked up in the current language.
// The columns go by the width of the LIST itself (a container query, so the sidebar and the window's scale do not matter),
// least needed first, so the Name column never drops below about 30% of the list and at least 180 px (DM-022, DM-020).
// Fixed widths: Size 96, Quality 80, Status 192, Speed 112, Time left 96, Added 176. Each limit is the width at which
// the columns still shown leave Name that room: Added goes below 1075, Time left below 825, Quality below 690,
// Speed below 580, Size below 470; Status stays.
export const HIDE_ADDED = "@max-[1074px]:hidden";
export const HIDE_TIME_LEFT = "@max-[824px]:hidden";
export const HIDE_QUALITY = "@max-[689px]:hidden";
export const HIDE_SPEED = "@max-[579px]:hidden";
export const HIDE_SIZE = "@max-[469px]:hidden";

const columns = (): { key: SortKey; label: string; className: string }[] => [
  { key: "name", label: t("list.name"), className: "w-auto" },
  { key: "size", label: t("list.size"), className: `w-24 text-right ${HIDE_SIZE}` },
  { key: "quality", label: t("list.quality"), className: `w-20 ${HIDE_QUALITY}` },
  { key: "status", label: t("list.status"), className: "w-48" },
  { key: "speed", label: t("list.speed"), className: `w-28 text-right ${HIDE_SPEED}` },
  { key: "timeLeft", label: t("list.timeLeft"), className: `w-24 text-right ${HIDE_TIME_LEFT}` },
  { key: "addedAt", label: t("list.added"), className: `w-44 ${HIDE_ADDED}` },
];

export function statusLabel(s: Status): string {
  return s === "waiting" ? t("waiting") : t(`status.${s as Exclude<Status, "waiting">}`);
}

/** What the row menu (and double-click) can do; each acts on the download's id. */
export interface RowActions {
  open: (d: Download) => void;
  openFolder: (d: Download) => void;
  resume: (d: Download) => void;
  pause: (d: Download) => void;
  copyLink: (d: Download) => void;
  moveToQueue: (d: Download, queue: number | null) => void;
  remove: (d: Download) => void;
  /** A whole playlist: resume (or retry) every entry, or pause every running one. */
  resumePlaylist: (playlist: number) => void;
  pausePlaylist: (playlist: number) => void;
}

const rowId = (id: number) => `download-row-${id}`;

/** A row of the list: a download (indented under its playlist), or a playlist heading. */
type Item =
  | { d: Download; indent: boolean }
  | { heading: { id: number; title: string; rows: Download[]; open: boolean } };

/** A playlist's heading row: its title, how many entries finished, their combined
 * speed, and Pause / Resume for the whole playlist. Not a download: never selected. */
function PlaylistHeading(props: { id: number; title: string; rows: Download[]; open: boolean; rowIndex: number; onFold: () => void; actions: RowActions }) {
  const { id, title, rows, open, rowIndex, onFold, actions } = props;
  const done = rows.filter((r) => r.status === "finished").length;
  const failed = rows.filter((r) => r.status === "failed").length;
  const speed = rows.reduce((n, r) => n + r.speed, 0);
  const pct = rows.length ? (done / rows.length) * 100 : 0;
  const Fold = open ? ChevronDown : ChevronRight;
  return (
    <tr data-row aria-rowindex={rowIndex} className="h-9 border-b border-border/60 bg-muted/40">
      <td className="px-3">
        <span className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={onFold}
            aria-expanded={open}
            aria-label={open ? t("playlist.collapse") : t("playlist.expand")}
            className="rounded-sm outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
          >
            <Fold className="size-4" aria-hidden />
          </button>
          <ListVideo className="size-4 shrink-0" aria-hidden />
          <span className="truncate font-medium" title={title}>
            {title}
          </span>
          <span className="ml-auto flex shrink-0 gap-0.5">
            <button
              type="button"
              disabled={!rows.some(canResume)}
              onClick={() => actions.resumePlaylist(id)}
              title={t("playlist.resumeHint")}
              aria-label={t("playlist.resume")}
              className="rounded-sm p-1 outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-40"
            >
              <Play className="size-3.5" aria-hidden />
            </button>
            <button
              type="button"
              disabled={!rows.some(canPause)}
              onClick={() => actions.pausePlaylist(id)}
              aria-label={t("playlist.pause")}
              title={t("playlist.pause")}
              className="rounded-sm p-1 outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-40"
            >
              <Pause className="size-3.5" aria-hidden />
            </button>
          </span>
        </span>
      </td>
      <td className={cn("px-3 text-right text-xs tabular-nums text-muted-foreground", HIDE_SIZE)}>{t("playlist.count", { count: rows.length })}</td>
      <td className={cn("px-3", HIDE_QUALITY)} />
      <td className="px-3">
        <div className="flex items-center gap-2">
          <Progress value={pct} className="h-1.5 flex-1" aria-label={t("playlist.done", { done, total: rows.length })} />
          <span className={cn("w-14 truncate text-xs tabular-nums", failed ? "text-destructive" : "text-muted-foreground")}>
            {done}/{rows.length}
          </span>
        </div>
      </td>
      <td className={cn("px-3 text-right tabular-nums", HIDE_SPEED)}>{formatSpeed(speed)}</td>
      <td className={cn("px-3", HIDE_TIME_LEFT)} />
      <td className={cn("px-3", HIDE_ADDED)} />
    </tr>
  );
}

function timeLeft(d: Download): number | null {
  if (d.status !== "downloading" || d.speed <= 0 || d.size === null) return null;
  return (d.size - d.received) / d.speed;
}

function sortValue(d: Download, k: SortKey): number | string | null {
  switch (k) {
    case "name":
      return d.name.toLowerCase();
    case "size":
      return d.size ?? -1;
    case "quality": {
      const m = mediaOf(d);
      return m && pictureLines(m);
    }
    case "status":
      return d.status;
    case "speed":
      return d.speed;
    case "timeLeft":
      return timeLeft(d) ?? Number.MAX_SAFE_INTEGER;
    case "addedAt":
      return d.addedAt;
  }
}

interface Props {
  downloads: Download[];
  selectedId: number | null;
  onSelect: (id: number | null) => void;
  actions: RowActions;
  queues: Queue[];
  loaded: boolean;
}

export function DownloadList({ downloads, selectedId, onSelect, actions, queues, loaded }: Props) {
  const [sort, setSort] = useState<{ key: SortKey; asc: boolean }>({ key: "addedAt", asc: false });

  // Sorting and grouping run only when the order can change (orderSignature): a progress
  // tick, which replaces every running row a few times a second, only swaps in the fresh
  // rows by id.
  const latest = useRef(downloads);
  latest.current = downloads;
  const signature = orderSignature(downloads, (d) => sortValue(d, sort.key));
  const layout = useMemo(() => {
    const out = [...latest.current];
    out.sort((a, b) => compareValues(sortValue(a, sort.key), sortValue(b, sort.key), sort.asc));
    return groupRows(out).map((g) => ({ group: g.group, ids: g.rows.map((r) => r.id) }));
    // `signature` stands in for `downloads`: it changes exactly when the order can.
  }, [signature, sort]);
  const byId = useMemo(() => new Map(downloads.map((d) => [d.id, d])), [downloads]);

  // Playlist entries are shown under their playlist's heading; a heading can be folded.
  const [folded, setFolded] = useState<Set<number>>(new Set());
  const items = useMemo(
    () =>
      layout.flatMap((g): Item[] => {
        const rows = g.ids.flatMap((id) => byId.get(id) ?? []);
        if (!g.group) return rows.map((d) => ({ d, indent: false }));
        const open = !folded.has(g.group.id);
        return [{ heading: { id: g.group.id, title: g.group.title, rows, open } }, ...(open ? rows.map((d) => ({ d, indent: true })) : [])];
      }),
    [layout, byId, folded],
  );
  /** The rows the arrow keys move through: folded playlists' entries are left out. */
  const shown = useMemo(() => items.flatMap((i) => ("d" in i ? [i.d] : [])), [items]);
  const fold = (id: number) =>
    setFolded((f) => {
      const next = new Set(f);
      if (!next.delete(id)) next.add(id);
      return next;
    });

  const selected = selectedId === null ? null : (byId.get(selectedId) ?? null);

  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Enter" && selected?.status === "finished") {
      e.preventDefault();
      actions.open(selected);
      return;
    }
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    if (shown.length === 0) return;
    const i = shown.findIndex((r) => r.id === selectedId);
    const next = e.key === "ArrowDown" ? Math.min(shown.length - 1, i + 1) : Math.max(0, i - 1);
    onSelect(shown[next < 0 ? 0 : next].id);
  };

  // Windowing (specs/ui.md, "Performance rules"): rows all have one height, so only those
  // on screen, plus a few, are drawn; two spacer rows stand in for the rest.
  const scroller = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewport, setViewport] = useState(800);
  const [rowHeight, setRowHeight] = useState(36);
  const [headerHeight, setHeaderHeight] = useState(32);
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const size = new ResizeObserver(() => setViewport(el.clientHeight));
    size.observe(el);
    return () => size.disconnect();
  }, []);
  // The real heights, measured once rows are drawn (borders and scaling included).
  useLayoutEffect(() => {
    const el = scroller.current;
    const row = el?.querySelector<HTMLElement>("tbody tr[data-row]");
    const head = el?.querySelector<HTMLElement>("thead");
    if (row && Math.abs(row.getBoundingClientRect().height - rowHeight) > 0.1) setRowHeight(row.getBoundingClientRect().height);
    if (head && Math.abs(head.getBoundingClientRect().height - headerHeight) > 0.1) setHeaderHeight(head.getBoundingClientRect().height);
  });
  const range = visibleRange(items.length, rowHeight, scrollTop, viewport - headerHeight);
  const selectedIndex = selectedId === null ? -1 : items.findIndex((i) => "d" in i && i.d.id === selectedId);
  /** The selected row is drawn now (not standing in a spacer), so it can be pointed at. */
  const selectedDrawn = selectedIndex >= range.start && selectedIndex < range.end;

  // Scroll to the selected row when the selection changes (arrow keys, a click), and
  // only then: progress ticks and re-sorting never pull the list back to it.
  const view = useRef({ selectedIndex, rowHeight, headerHeight });
  view.current = { selectedIndex, rowHeight, headerHeight };
  const revealed = useRef<number | null>(null);
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const v = view.current;
    const to = revealSelection(revealed.current, selectedId, v.selectedIndex, v.rowHeight, el.scrollTop, el.clientHeight - v.headerHeight);
    revealed.current = selectedId;
    if (to !== null) el.scrollTop = to;
  }, [selectedId]);

  return (
    <ContextMenu>
    <ContextMenuTrigger asChild>
    <div ref={scroller} onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)} className="@container min-h-0 flex-1 overflow-auto">
      <table
        role="grid"
        aria-label={t("list.label")}
        aria-activedescendant={selectedId !== null && selectedDrawn ? rowId(selectedId) : undefined}
        aria-rowcount={items.length + 1}
        tabIndex={0}
        onKeyDown={onKey}
        // The name keeps room in a narrow window by dropping the least needed columns, never by scrolling sideways (DM-020).
        className="w-full table-fixed border-collapse text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
      >
        <thead className="sticky top-0 z-10 bg-background">
          <tr className="border-b">
            {columns().map((c) => {
              const active = sort.key === c.key;
              return (
                <th
                  key={c.key}
                  scope="col"
                  aria-sort={active ? (sort.asc ? "ascending" : "descending") : "none"}
                  className={cn("h-8 px-3 font-medium text-muted-foreground", c.className)}
                >
                  <button
                    type="button"
                    // Quality starts with the highest.
                    onClick={() => setSort({ key: c.key, asc: active ? !sort.asc : c.key !== "quality" })}
                    className={cn(
                      "inline-flex items-center gap-1 rounded-sm outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring",
                      c.className.includes("text-right") && "flex-row-reverse",
                    )}
                  >
                    {c.label}
                    {active && (sort.asc ? <ArrowUp className="size-3" aria-hidden /> : <ArrowDown className="size-3" aria-hidden />)}
                  </button>
                </th>
              );
            })}
          </tr>
        </thead>
        <tbody>
          {range.before > 0 && <tr aria-hidden style={{ height: range.before }} />}
          {items.slice(range.start, range.end).map((item, i) => {
            const rowIndex = range.start + i + 2; // the header is row 1
            if ("heading" in item) {
              const h = item.heading;
              return <PlaylistHeading key={`playlist-${h.id}`} {...h} rowIndex={rowIndex} onFold={() => fold(h.id)} actions={actions} />;
            }
            const { d, indent } = item;
            const pct = d.size ? Math.min(100, (d.received / d.size) * 100) : 0;
            const selected = d.id === selectedId;
            const media = mediaOf(d);
            return (
              <tr
                key={d.id}
                id={rowId(d.id)}
                data-row
                aria-rowindex={rowIndex}
                aria-selected={selected}
                onClick={() => onSelect(d.id)}
                onContextMenu={() => onSelect(d.id)}
                onDoubleClick={() => d.status === "finished" && actions.open(d)}
                className={cn(
                  "h-9 scroll-mt-8 border-b border-border/60 transition-colors duration-120",
                  selected ? "bg-primary/12" : "hover:bg-muted/60",
                )}
              >
                <td className={cn("overflow-hidden px-3", indent && "pl-9")} title={d.url}>
                  <span className="flex items-center gap-1.5">
                    <span className="truncate">{d.name}</span>
                    {cannotPause(d) && (
                      <span title={cannotPauseText()} className="flex shrink-0 items-center gap-1 text-xs text-amber-700 dark:text-amber-300">
                        <Ban className="size-3.5" aria-hidden />
                        {t("list.cannotPause")}
                      </span>
                    )}
                    {media && <span className="shrink-0 rounded border px-1 text-xs text-muted-foreground">{qualityLabel(media)}</span>}
                    {isMkvVideo(d) && (
                      <span className="shrink-0 rounded border px-1 text-xs text-muted-foreground" title={t("list.mkvHint")}>
                        {t("list.mkv")}
                      </span>
                    )}
                  </span>
                </td>
                <td className={cn("px-3 text-right tabular-nums", HIDE_SIZE)}>{formatBytes(d.size)}</td>
                <td className={cn("truncate px-3", HIDE_QUALITY)}>{media ? qualityLabel(media) : <span className="text-muted-foreground">{t("list.noQuality")}</span>}</td>
                <td className="px-3">
                  {d.status === "downloading" && d.stalled ? (
                    <span role="status" className="text-xs text-amber-700 dark:text-amber-300">
                      {t("list.notAnswering")}
                    </span>
                  ) : d.status === "downloading" && d.merging ? (
                    <div className="flex items-center gap-2">
                      <div role="progressbar" aria-label={t("list.joining")} className="progress-indeterminate h-1.5 flex-1 overflow-hidden rounded-full bg-muted" />
                      <span className="w-14 text-xs text-muted-foreground">{t("list.merging")}</span>
                    </div>
                  ) : d.status === "downloading" && d.size === null ? (
                    <div className="flex items-center gap-2">
                      <div role="progressbar" aria-label={t("list.sizeUnknown")} className="progress-indeterminate h-1.5 flex-1 overflow-hidden rounded-full bg-muted" />
                      <span className="w-14 text-xs text-muted-foreground">{formatBytes(d.received)}</span>
                    </div>
                  ) : d.status === "downloading" || d.status === "paused" || (d.status === "waiting" && d.received > 0) ? (
                    <div className="flex items-center gap-2">
                      <Progress value={pct} className="h-1.5 flex-1" aria-label={t("list.progress", { status: statusLabel(d.status), percent: Math.round(pct) })} />
                      <span className="w-14 text-xs tabular-nums text-muted-foreground">
                        {d.status === "downloading" ? `${Math.round(pct)}%` : statusLabel(d.status)}
                      </span>
                    </div>
                  ) : (
                    <span
                      title={d.error ? msgText(d.error) : undefined}
                      className={cn("text-xs", d.status === "failed" ? "text-destructive" : "text-muted-foreground")}
                    >
                      {statusLabel(d.status)}
                    </span>
                  )}
                </td>
                <td className={cn("px-3 text-right tabular-nums", HIDE_SPEED)}>{formatSpeed(d.speed)}</td>
                <td className={cn("px-3 text-right tabular-nums", HIDE_TIME_LEFT)}>{formatTimeLeft(timeLeft(d))}</td>
                <td className={cn("truncate px-3 text-muted-foreground", HIDE_ADDED)}>{formatDate(d.addedAt)}</td>
              </tr>
            );
          })}
          {range.after > 0 && <tr aria-hidden style={{ height: range.after }} />}
        </tbody>
      </table>
      {loaded && downloads.length === 0 && (
        <p className="p-8 text-center text-sm text-muted-foreground">{t("list.empty")}</p>
      )}
    </div>
    </ContextMenuTrigger>
    {selected && (
      <ContextMenuContent className="w-52">
        <ContextMenuItem disabled={selected.status !== "finished"} onSelect={() => actions.open(selected)}>
          <ExternalLink aria-hidden /> {t("common.open")}
        </ContextMenuItem>
        <ContextMenuItem onSelect={() => actions.openFolder(selected)}>
          <FolderOpen aria-hidden /> {t("common.openFolder")}
        </ContextMenuItem>
        <ContextMenuSeparator />
        <ContextMenuItem disabled={!canResume(selected)} onSelect={() => actions.resume(selected)}>
          <Play aria-hidden /> {t("common.resume")}
        </ContextMenuItem>
        <ContextMenuItem disabled={!canPause(selected)} onSelect={() => actions.pause(selected)}>
          <Pause aria-hidden /> {cannotPause(selected) ? t("list.pauseNotPossible") : t("common.pause")}
        </ContextMenuItem>
        <ContextMenuSub>
          <ContextMenuSubTrigger>
            <Clock aria-hidden /> {t("moveToQueue")}
          </ContextMenuSubTrigger>
          <ContextMenuSubContent className="w-48">
            {[{ id: null as number | null, name: t("mainQueue") }, ...queues].map((q) => (
              <ContextMenuItem key={q.id ?? "main"} onSelect={() => actions.moveToQueue(selected, q.id)}>
                {(selected.queue ?? null) === q.id ? <Check aria-hidden /> : <span className="size-4" aria-hidden />}
                <span className="truncate">{q.name}</span>
              </ContextMenuItem>
            ))}
          </ContextMenuSubContent>
        </ContextMenuSub>
        {selected.playlist && (
          <>
            <ContextMenuItem onSelect={() => selected.playlist && actions.resumePlaylist(selected.playlist.id)}>
              <Play aria-hidden /> {t("playlist.resume")}
            </ContextMenuItem>
            <ContextMenuItem onSelect={() => selected.playlist && actions.pausePlaylist(selected.playlist.id)}>
              <Pause aria-hidden /> {t("playlist.pause")}
            </ContextMenuItem>
          </>
        )}
        <ContextMenuItem onSelect={() => actions.copyLink(selected)}>
          <Copy aria-hidden /> {t("list.copyLink")}
        </ContextMenuItem>
        <ContextMenuSeparator />
        <ContextMenuItem variant="destructive" onSelect={() => actions.remove(selected)}>
          <Trash2 aria-hidden /> {t("common.delete")}
        </ContextMenuItem>
      </ContextMenuContent>
    )}
    </ContextMenu>
  );
}
