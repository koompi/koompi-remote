import { Button, Kbd, Tooltip, type ButtonProps } from "@heroui/react";
import type { ReactNode } from "react";
import { ariaShortcut, shortcutLabel } from "../hooks/useAppShortcuts";

type Placement = "top" | "bottom" | "left" | "right";

interface IconButtonProps extends Omit<ButtonProps, "children" | "isIconOnly" | "aria-label"> {
  /** Accessible name, also shown as the tooltip. */
  label: string;
  children: ReactNode;
  tooltipPlacement?: Placement;
  /** A keyboard shortcut key ("," for ⌘, / Ctrl+,), shown in the tooltip. */
  shortcut?: string;
}

/** Icon-only HeroUI Button with a matching Tooltip (and its shortcut, if any). */
export function IconButton({
  label,
  children,
  tooltipPlacement = "bottom",
  variant = "ghost",
  shortcut,
  ...props
}: IconButtonProps) {
  return (
    <Tooltip>
      <Button
        isIconOnly
        aria-label={label}
        aria-keyshortcuts={shortcut ? ariaShortcut(shortcut) : undefined}
        variant={variant}
        {...props}
      >
        {children}
      </Button>
      <Tooltip.Content placement={tooltipPlacement} className="flex items-center gap-2">
        {label}
        {shortcut && <Kbd className="tabular">{shortcutLabel(shortcut)}</Kbd>}
      </Tooltip.Content>
    </Tooltip>
  );
}
