/**
 * Ref callback for a scroll area: keeps `data-above` / `data-below` on it
 * ("true" while content is hidden past that edge), so CSS can draw a flat
 * rule there as the cue. Returns its cleanup (React 19 ref cleanup), so it
 * follows an element that mounts and unmounts, such as a tab panel.
 */
export function trackScrollEdges(element: HTMLElement | null): (() => void) | undefined {
  if (!element) return undefined;
  const update = () => {
    const { scrollTop, clientHeight, scrollHeight } = element;
    element.dataset.above = String(scrollTop > 1);
    element.dataset.below = String(scrollTop + clientHeight < scrollHeight - 1);
  };
  update();
  element.addEventListener("scroll", update, { passive: true });
  const resize = new ResizeObserver(update);
  resize.observe(element);
  // Rows added or removed while the area is at its cap don't resize it.
  const mutation = new MutationObserver(update);
  mutation.observe(element, { childList: true, subtree: true });
  return () => {
    element.removeEventListener("scroll", update);
    resize.disconnect();
    mutation.disconnect();
  };
}
