import { useEffect, useRef } from "react";
import { mountUpdatesSection } from "ks-utility";
import { updatesDriver, updatesOptions } from "./appUpdate";

/** Settings → Updates: ks-utility's shared section, styled in index.css (`.ks-update-*`). */
export function UpdatesPanel() {
  const host = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = host.current;
    if (!el) return;
    const section = mountUpdatesSection(el as unknown as Parameters<typeof mountUpdatesSection>[0], updatesDriver, updatesOptions(el));
    return () => section.destroy();
  }, []);
  return <div id="app-updates" ref={host} className="scroll-mt-2" />;
}
