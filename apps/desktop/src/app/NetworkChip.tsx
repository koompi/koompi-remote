import { Chip, Tooltip } from "@heroui/react";
import { VerifiedShield } from "../components/VerifiedShield";
import { useT } from "../i18n";
import { useApp } from "./store";

/**
 * Rendezvous connection status, shown in the title strip. The status is in
 * words beside a success dot; the verified shield appears only once this
 * device is registered.
 */
export function NetworkChip() {
  const t = useT();
  const status = useApp((s) => s.localInfo?.status ?? "connecting");
  const server = useApp((s) => s.localInfo?.server ?? "");

  return (
    <Tooltip>
      <Tooltip.Trigger aria-label={`${t.network[status]} — ${t.network.tooltip(server)}`} className="rounded-md">
        <Chip size="sm" className="glass-flat h-7 gap-2 ps-2.5 pe-3 text-foreground">
          <span
            aria-hidden="true"
            className={
              status === "online"
                ? "size-2 rounded-full bg-success-soft-foreground"
                : `quiet-dot ${status === "connecting" ? "motion-safe:animate-pulse" : ""}`
            }
          />
          <Chip.Label className="text-[13px]">{t.network[status]}</Chip.Label>
          {status === "online" && <VerifiedShield />}
        </Chip>
      </Tooltip.Trigger>
      <Tooltip.Content placement="bottom">{t.network.tooltip(server)}</Tooltip.Content>
    </Tooltip>
  );
}
