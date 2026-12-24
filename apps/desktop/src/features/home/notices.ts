import { useApp } from "../../app/store";
import type { OsPermissions, PermissionState } from "../../lib/bridge";

const needsAction = (state: PermissionState | undefined) => state === "denied" || state === "not_determined";
const KINDS = ["screenRecording", "accessibility"] as const satisfies readonly (keyof OsPermissions)[];

/**
 * The macOS permissions still missing, or on Linux with Wayland the desktop's
 * one question about sharing the screen, while their notice is showing (empty
 * once granted, after "Later", and on Windows and Linux with X11, where Rust
 * reports them as not applicable).
 */
export function useMissingPermissions(): (keyof OsPermissions)[] {
  const permissions = useApp((s) => s.osPermissions);
  const dismissed = useApp((s) => s.permissionsBannerDismissed);
  if (!permissions || dismissed) return [];
  return KINDS.filter((kind) => needsAction(permissions[kind]));
}

/**
 * Home is set up: online, with an address to read out and no notice asking
 * for anything. Until then Home shows only what setup needs.
 */
export function useHomeReady(): boolean {
  const online = useApp((s) => s.localInfo?.status === "online" && !!s.localInfo.id);
  const asking = useMissingPermissions().length > 0;
  return online && !asking;
}
