import { Button, Tooltip, type ButtonProps } from "@heroui/react";
import type { ReactNode } from "react";

type Placement = "top" | "bottom" | "left" | "right";

interface IconButtonProps extends Omit<ButtonProps, "children" | "isIconOnly" | "aria-label"> {
  /** Accessible name, also shown as the tooltip. */
  label: string;
  children: ReactNode;
  tooltipPlacement?: Placement;
}

/** Icon-only HeroUI Button with a matching Tooltip. */
export function IconButton({ label, children, tooltipPlacement = "bottom", variant = "ghost", ...props }: IconButtonProps) {
  return (
    <Tooltip>
      <Button isIconOnly aria-label={label} variant={variant} {...props}>
        {children}
      </Button>
      <Tooltip.Content placement={tooltipPlacement}>{label}</Tooltip.Content>
    </Tooltip>
  );
}
