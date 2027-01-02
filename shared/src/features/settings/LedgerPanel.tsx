import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { ChoiceRow } from "@/features/settings/ChoiceRow";
import { fromOnOff, toOnOff } from "@/features/settings/choices";
import { api, message, type LedgerSettings, type OfflineNoteKind } from "@/features/downloads/api";
import { t, type TextKey } from "@/lib/i18n";

const NOTE_KINDS: { value: OfflineNoteKind; label: TextKey }[] = [
  { value: "bug", label: "ledger.kindBug" },
  { value: "ux_polish", label: "ledger.kindUxPolish" },
  { value: "idea", label: "ledger.kindIdea" },
];

interface Props {
  enabled: boolean;
  onEnabledChange: (enabled: boolean) => void;
}

/** Settings → Issue & idea notes (Spec 96 §2): local-only 15-day fault journal and offline note box. */
export function LedgerPanel({ enabled, onEnabledChange }: Props) {
  const [info, setInfo] = useState<LedgerSettings | null>(null);
  const [kind, setKind] = useState<OfflineNoteKind>("bug");
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<{ kind: "ok" | "error"; text: string } | null>(null);

  useEffect(() => {
    let active = true;
    api.ledgerSettings().then(
      (v) => {
        if (!active) return;
        setInfo(v);
      },
      () => {},
    );
    return () => {
      active = false;
    };
  }, []);

  const toggle = async (next: boolean) => {
    setStatus(null);
    onEnabledChange(next);
    try {
      const saved = await api.setLedgerEnabled(next);
      setInfo(saved);
    } catch (e) {
      onEnabledChange(!next);
      setStatus({ kind: "error", text: message(e) });
    }
  };

  const submit = async () => {
    const trimmed = text.trim();
    if (!trimmed) {
      setStatus({ kind: "error", text: t("ledger.noteEmpty") });
      return;
    }
    setBusy(true);
    setStatus(null);
    try {
      const saved = await api.submitOfflineNote(kind, "settings", trimmed);
      setText("");
      setInfo((prev) => ({
        enabled: prev?.enabled ?? enabled,
        retentionDays: prev?.retentionDays ?? 15,
        openNoteCount: saved.openNoteCount,
      }));
      setStatus({ kind: "ok", text: t("ledger.saved", { count: saved.openNoteCount }) });
    } catch (e) {
      setStatus({ kind: "error", text: message(e) });
    } finally {
      setBusy(false);
    }
  };

  const onOff = [
    { value: "on", label: t("settings.on") },
    { value: "off", label: t("settings.off") },
  ];

  return (
    <section className="grid gap-3">
      <h3 className="text-sm font-semibold">{t("ledger.title")}</h3>
      <ChoiceRow
        id="set-ledger-enabled"
        label={t("ledger.journalLabel")}
        hint={t("ledger.journalHint", { days: info?.retentionDays ?? 15 })}
        value={toOnOff(enabled)}
        onChange={(v) => void toggle(fromOnOff(v))}
        choices={onOff}
      />
      <div className="grid gap-2">
        <Label htmlFor="ledger-note-text">{t("ledger.noteHeading")}</Label>
        <p className="text-xs text-muted-foreground">{t("ledger.noteHint")}</p>
        <div className="flex flex-wrap gap-1.5" role="group" aria-label={t("ledger.kindLabel")}>
          {NOTE_KINDS.map((item) => (
            <Button
              key={item.value}
              type="button"
              size="sm"
              variant={kind === item.value ? "default" : "outline"}
              onClick={() => setKind(item.value)}
            >
              {t(item.label)}
            </Button>
          ))}
        </div>
        <textarea
          id="ledger-note-text"
          rows={3}
          maxLength={2000}
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder={t("ledger.notePlaceholder")}
          className="min-h-20 w-full rounded-md border border-input bg-background px-3 py-2 text-sm shadow-xs outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50"
        />
        <div className="flex items-center gap-2">
          <Button type="button" size="sm" variant="outline" disabled={busy} onClick={() => void submit()}>
            {t("ledger.submit")}
          </Button>
          {info && info.openNoteCount > 0 && (
            <span className="text-xs text-muted-foreground">{t("ledger.openCount", { count: info.openNoteCount })}</span>
          )}
        </div>
        {status && (
          <p
            role={status.kind === "error" ? "alert" : "status"}
            aria-live="polite"
            className={status.kind === "error" ? "text-xs text-destructive" : "text-xs text-muted-foreground"}
          >
            {status.text}
          </p>
        )}
      </div>
    </section>
  );
}
