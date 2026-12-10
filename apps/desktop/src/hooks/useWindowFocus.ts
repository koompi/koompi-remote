import { useEffect, useRef } from "react";

/** Calls `callback` whenever the app window regains focus. */
export function useWindowFocus(callback: () => void) {
  const ref = useRef(callback);
  useEffect(() => {
    ref.current = callback;
  });
  useEffect(() => {
    const onFocus = () => ref.current();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, []);
}
