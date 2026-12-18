"use client";
// A link that leans a few pixels toward the pointer: small, quick, only for a fine pointer, and off for
// reduced motion. The offset is written to two CSS variables; the stylesheet decides how it moves.
import Link from "next/link";
import { useRef, type ComponentProps } from "react";

export function MagneticLink({ children, ...rest }: ComponentProps<typeof Link>) {
  const ref = useRef<HTMLAnchorElement>(null);
  const allowed = () => matchMedia("(pointer: fine) and (prefers-reduced-motion: no-preference)").matches;
  const move = (e: React.PointerEvent<HTMLAnchorElement>) => {
    const el = ref.current;
    if (!el || !allowed()) return;
    const r = el.getBoundingClientRect();
    const dx = (e.clientX - (r.left + r.width / 2)) / r.width;
    const dy = (e.clientY - (r.top + r.height / 2)) / r.height;
    el.style.setProperty("--tx", `${(dx * 9).toFixed(2)}px`);
    el.style.setProperty("--ty", `${(dy * 7).toFixed(2)}px`);
  };
  const leave = () => {
    ref.current?.style.removeProperty("--tx");
    ref.current?.style.removeProperty("--ty");
  };
  return (
    <Link {...rest} ref={ref} onPointerMove={move} onPointerLeave={leave} onBlur={leave}>
      {children}
    </Link>
  );
}
