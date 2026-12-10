import { useEffect, useRef, useState, type RefObject } from "react";

/** What the arrows and page dots need to know about a scroll-snap track. */
export interface CarouselState {
  /** More cards than fit: arrows and dots show. */
  overflowing: boolean;
  atStart: boolean;
  atEnd: boolean;
  pages: number;
  /** Zero-based page nearest the current scroll position. */
  page: number;
}

const AT_REST: CarouselState = { overflowing: false, atStart: true, atEnd: true, pages: 1, page: 0 };

const px = (value: string) => parseFloat(value) || 0;

/**
 * Scroll positions of each page: as many whole cards as fit per page, the
 * last page ending at the track's end. Read from scrollLeft (km and en are
 * both left to right).
 */
function measure(track: HTMLElement, slideSelector: string): { state: CarouselState; positions: number[] } {
  const slides = track.querySelectorAll<HTMLElement>(slideSelector);
  const max = track.scrollWidth - track.clientWidth;
  if (max <= 1 || slides.length < 2) return { state: AT_REST, positions: [0] };

  const style = getComputedStyle(track);
  const step = slides[1].offsetLeft - slides[0].offsetLeft;
  const gap = step - slides[0].offsetWidth;
  const view = track.clientWidth - px(style.paddingLeft) - px(style.paddingRight);
  const pageWidth = Math.max(1, Math.floor((view + gap) / step)) * step;

  const positions: number[] = [];
  for (let left = 0; left < max - 1; left += pageWidth) positions.push(left);
  positions.push(max);

  const left = track.scrollLeft;
  let page = 0;
  positions.forEach((position, index) => {
    if (Math.abs(position - left) < Math.abs(positions[page] - left)) page = index;
  });
  return {
    state: { overflowing: true, atStart: left <= 1, atEnd: left >= max - 1, pages: positions.length, page },
    positions,
  };
}

const same = (a: CarouselState, b: CarouselState) =>
  a.overflowing === b.overflowing && a.atStart === b.atStart && a.atEnd === b.atEnd && a.pages === b.pages && a.page === b.page;

/**
 * A scroll-snap carousel's controls: whether it overflows, where it is, and
 * paging by arrow or dot. The track does the scrolling (trackpad swipes,
 * snap, smooth or instant per the CSS); this only reads it and scrolls it to
 * a page. No autoplay.
 */
export function useCarousel(trackRef: RefObject<HTMLElement | null>, slideSelector: string, count: number) {
  const [state, setState] = useState<CarouselState>(AT_REST);
  const positionsRef = useRef<number[]>([0]);

  useEffect(() => {
    const track = trackRef.current;
    if (!track) return undefined;
    let frame = 0;
    const update = () => {
      frame = 0;
      const { state: next, positions } = measure(track, slideSelector);
      positionsRef.current = positions;
      setState((previous) => (same(previous, next) ? previous : next));
    };
    const schedule = () => {
      if (!frame) frame = requestAnimationFrame(update);
    };
    // Window and form changes (full / compact cards) resize the track or
    // its slides; swipes and paging scroll it.
    const resize = new ResizeObserver(schedule);
    resize.observe(track);
    for (const slide of track.querySelectorAll(slideSelector)) resize.observe(slide);
    track.addEventListener("scroll", schedule, { passive: true });
    update();
    return () => {
      cancelAnimationFrame(frame);
      resize.disconnect();
      track.removeEventListener("scroll", schedule);
    };
  }, [trackRef, slideSelector, count]);

  // `behavior` left out: the track's CSS scroll-behavior decides (smooth, or
  // instant under reduced motion).
  const scrollTo = (left: number) => trackRef.current?.scrollTo({ left });
  const step = (direction: 1 | -1) => {
    const track = trackRef.current;
    if (!track) return;
    const left = track.scrollLeft;
    const positions = positionsRef.current;
    const target =
      direction > 0 ? positions.find((p) => p > left + 1) : [...positions].reverse().find((p) => p < left - 1);
    if (target !== undefined) scrollTo(target);
  };

  /**
   * Bring a card that took focus wholly into view. Not scrollIntoView: with
   * mandatory snap the browser then snaps to the nearest card start, which
   * can leave the focused card cut at the edge. This picks the nearest card
   * start that shows all of it.
   */
  const reveal = (slide: Element) => {
    const track = trackRef.current;
    if (!track) return;
    const style = getComputedStyle(track);
    const padStart = px(style.scrollPaddingLeft);
    const padEnd = px(style.scrollPaddingRight);
    const origin = track.getBoundingClientRect().left - track.scrollLeft;
    const box = slide.getBoundingClientRect();
    const start = box.left - origin;
    const max = track.scrollWidth - track.clientWidth;
    const lowest = box.right - origin + padEnd - track.clientWidth;
    const highest = start - padStart;
    const left = track.scrollLeft;
    if (left > highest + 1) scrollTo(Math.max(0, highest));
    else if (left < lowest - 1) {
      const starts = [...track.querySelectorAll(slideSelector)].map((s) => s.getBoundingClientRect().left - origin - padStart);
      scrollTo(Math.min(max, ...starts.filter((p) => p >= lowest - 1)));
    }
  };

  return {
    state,
    next: () => step(1),
    previous: () => step(-1),
    goTo: (page: number) => scrollTo(positionsRef.current[page] ?? 0),
    reveal,
  };
}
