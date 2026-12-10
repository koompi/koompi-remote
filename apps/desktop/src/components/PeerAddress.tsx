import { displayPeerId } from "../lib/format";

interface PeerAddressProps {
  id: string;
  className?: string;
  /** Allow selecting the text (the device's own ID, fingerprint…). */
  selectable?: boolean;
}

/** A peer address rendered as "123 456 789" with tabular digits. */
export function PeerAddress({ id, className = "", selectable = false }: PeerAddressProps) {
  return (
    <span className={`tabular whitespace-nowrap ${selectable ? "select-text" : ""} ${className}`}>
      {displayPeerId(id)}
    </span>
  );
}
