import { FileArrowUp, HandStop, PlugConnection } from "@gravity-ui/icons";
import { useApp } from "../../app/store";
import { useT } from "../../i18n";
import type { SessionInfo } from "../../lib/bridge";

/**
 * Over the remote screen while files from Finder / File Explorer are dragged
 * onto it: where they will go, or why they can't (app/files.ts sends them on
 * drop). Pointer events stay on so the drop lands on this session's zone.
 */
export function FileDropOverlay({ info, who }: { info: SessionInfo; who: string }) {
  const t = useT();
  const drag = useApp((s) => s.fileDrag);
  if (!drag || drag.target !== info.sessionId) return null;

  const connected = info.state === "connected";
  const allowed = connected && (info.granted?.fileTransfer ?? false);

  const [icon, title, body] = allowed
    ? [<FileArrowUp key="icon" className="size-7" />, t.files.dropTitle(who), `${t.files.dropCount(drag.count)} · ${t.files.dropBody}`]
    : connected
      ? [<HandStop key="icon" className="size-7" />, t.files.notAllowedTitle(who), t.files.notAllowedBody]
      : [<PlugConnection key="icon" className="size-7" />, t.files.dropNotConnected, null];

  return (
    <div className="kr-drop" data-allowed={allowed} role="status" aria-live="polite">
      <div className="kr-drop__card glass kr-rise">
        <span aria-hidden="true" className="kr-drop__icon">
          {icon}
        </span>
        <span className="text-base font-medium text-pretty text-foreground">{title}</span>
        {body && <span className="text-sm text-pretty text-muted">{body}</span>}
      </div>
    </div>
  );
}
