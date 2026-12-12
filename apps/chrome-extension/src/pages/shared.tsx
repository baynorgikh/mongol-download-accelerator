import type { ConnState } from "../native";
import { t, type Lang } from "@mda/ui";

export function ConnBadge({ state, lang }: { state: ConnState; lang: Lang }) {
  const on = state === "connected";
  const text = on ? t(lang, "connected")
    : state === "connecting" ? t(lang, "connecting")
    : state === "host_missing" ? t(lang, "hostMissing")
    : t(lang, "disconnected");
  return (
    <div className="conn" title={text}>
      <span className={`mda-dot ${on ? "mda-dot--on" : "mda-dot--off"}`} />
      <span>{text}</span>
    </div>
  );
}
