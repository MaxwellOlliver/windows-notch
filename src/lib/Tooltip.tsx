import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTauriEvent } from "./hooks";

const DELAY = 600;
/** Space between the tooltip and what it describes, and between it and the window's edge. */
const SPACE = 6;

/** What to say about an element, if anything. */
function tipFor(element: HTMLElement) {
  const { tip, name } = element.dataset;
  if (tip) return tip;
  // A name is already on screen, so it only needs a tooltip when part of it is cut off.
  const cut = [element, ...element.querySelectorAll<HTMLElement>("*")].some(
    (e) => getComputedStyle(e).overflow === "hidden" && (e.scrollWidth > e.clientWidth || e.scrollHeight > e.clientHeight + 1),
  );
  return cut ? name : undefined;
}

/**
 * The window's only tooltip. It shows after a moment on any element with `data-tip`, or with
 * `data-name` when that name does not fit.
 */
export function Tooltip() {
  const [shown, setShown] = useState<{ text: string; target: HTMLElement } | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const hide = useRef(() => {});

  useEffect(() => {
    let target: HTMLElement | null = null;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const clear = () => {
      clearTimeout(timer);
      setShown(null);
    };
    const point = (next: HTMLElement | null) => {
      if (next === target) return;
      target = next;
      clear();
      if (!next) return;
      timer = setTimeout(() => {
        const text = next.isConnected && tipFor(next);
        if (text) setShown({ text, target: next });
      }, DELAY);
    };
    const find = (e: Event) => (e.target instanceof Element ? e.target.closest<HTMLElement>("[data-tip], [data-name]") : null);
    const over = (e: Event) => point(find(e));
    const leave = () => point(null);
    const focus = (e: Event) => point(e.target instanceof Element && e.target.matches(":focus-visible") ? find(e) : null);
    hide.current = leave;

    document.addEventListener("pointerover", over);
    document.documentElement.addEventListener("pointerleave", leave);
    document.addEventListener("focusin", focus);
    document.addEventListener("focusout", leave);
    // These keep the target, so the tooltip stays away until the mouse comes back.
    for (const name of ["pointerdown", "keydown", "scroll"]) document.addEventListener(name, clear, true);
    return () => {
      clearTimeout(timer);
      document.removeEventListener("pointerover", over);
      document.documentElement.removeEventListener("pointerleave", leave);
      document.removeEventListener("focusin", focus);
      document.removeEventListener("focusout", leave);
      for (const name of ["pointerdown", "keydown", "scroll"]) document.removeEventListener(name, clear, true);
    };
  }, []);
  // Outside the notch the window lets the mouse through and may not hear that it left.
  useTauriEvent<boolean>("notch-hover", (inside) => !inside && hide.current());

  // What it describes can go away under a still mouse, such as when a list refreshes.
  useEffect(() => {
    if (!shown) return;
    const timer = setInterval(() => !shown.target.isConnected && hide.current(), 200);
    return () => clearInterval(timer);
  }, [shown]);

  useLayoutEffect(() => {
    if (!shown || !box.current) return;
    const { style, offsetWidth: width, offsetHeight: height } = box.current;
    const around = shown.target.getBoundingClientRect();
    const left = around.left + (around.width - width) / 2;
    const below = around.bottom + SPACE;
    style.left = `${Math.max(SPACE, Math.min(left, innerWidth - width - SPACE))}px`;
    style.top = `${below + height + SPACE <= innerHeight ? below : around.top - height - SPACE}px`;
  }, [shown]);

  // Screen readers get the same words from the element itself.
  return shown && <div ref={box} className="tooltip" aria-hidden>{shown.text}</div>;
}
