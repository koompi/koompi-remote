import { Description, Switch } from "@heroui/react";
import type { ReactNode } from "react";

interface PermissionSwitchProps {
  label: string;
  description?: string;
  icon?: ReactNode;
  isSelected: boolean;
  isDisabled?: boolean;
  onChange?: (selected: boolean) => void;
  size?: "sm" | "md";
}

/** A labelled switch row: icon + label on the left, control on the right. */
export function PermissionSwitch({
  label,
  description,
  icon,
  isSelected,
  isDisabled,
  onChange,
  size = "md",
}: PermissionSwitchProps) {
  return (
    <Switch
      size={size}
      isSelected={isSelected}
      isDisabled={isDisabled}
      onChange={onChange}
      className="w-full"
    >
      <Switch.Content className="w-full justify-between gap-4">
        <span className="flex min-w-0 items-center gap-2.5 text-sm text-foreground">
          {icon && <span className="flex shrink-0 text-muted">{icon}</span>}
          <span className="truncate">{label}</span>
        </span>
        <Switch.Control>
          <Switch.Thumb />
        </Switch.Control>
      </Switch.Content>
      {description && <Description className={icon ? "ps-6.5" : "ps-0"}>{description}</Description>}
    </Switch>
  );
}
