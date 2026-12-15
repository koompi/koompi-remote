import { toast } from "@heroui/react";
import { useCallback, useEffect, useRef, useState } from "react";
import { notifyError } from "../app/actions";
import { getT } from "../i18n";

/** Copy text to the clipboard; `copied` is true for ~1.5 s afterwards. */
export function useCopy(): [boolean, (text: string) => void] {
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);

  useEffect(() => () => clearTimeout(timer.current), []);

  const copy = useCallback((text: string) => {
    navigator.clipboard
      .writeText(text)
      .then(() => {
        setCopied(true);
        toast.success(getT().common.copied, { timeout: 2000 });
        clearTimeout(timer.current);
        timer.current = setTimeout(() => setCopied(false), 1500);
      })
      .catch((error) => notifyError((t) => t.errors.failed.copy, error));
  }, []);

  return [copied, copy];
}
