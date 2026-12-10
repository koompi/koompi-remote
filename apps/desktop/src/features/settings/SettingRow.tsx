import { Description } from "@heroui/react";
import type { ReactNode } from "react";

/** Label + help text on the left, control on the right. */
export function SettingRow({
  label,
  description,
  children,
  id,
}: {
  label: string;
  description?: ReactNode;
  children?: ReactNode;
  /** id of the label text, for `aria-labelledby` on the control. */
  id?: string;
}) {
  return (
    <div className="flex items-center justify-between gap-6 py-3">
      <div className="flex min-w-0 flex-col gap-0.5">
        <span id={id} className="text-sm font-medium text-foreground">
          {label}
        </span>
        {description && <Description className="text-xs text-pretty">{description}</Description>}
      </div>
      {children && <div className="flex shrink-0 items-center gap-2">{children}</div>}
    </div>
  );
}

/** A titled group of rows separated by hairlines. */
export function SettingSection({ title, children }: { title?: string; children: ReactNode }) {
  return (
    <section className="flex flex-col">
      {title && <h3 className="pt-3 pb-1 text-xs font-medium text-muted">{title}</h3>}
      <div className="flex flex-col [&>*+*]:border-t [&>*+*]:border-separator">{children}</div>
    </section>
  );
}
