"use client";
// Outline icon set of the design system: drawn for this project on a 24 px grid, round caps and joins.
// The stroke is 1.5 px at every rendered size (16, 20 and 24): the viewBox scales, the stroke width is
// compensated. Icons are decorative unless a `label` is given.
import type { ReactNode, SVGProps } from "react";

const dot = (cx: number, cy: number) => <circle cx={cx} cy={cy} r="1.1" fill="currentColor" stroke="none" />;

const PATHS = {
  search: (<><circle cx="11" cy="11" r="6.5" /><path d="m16 16 4.5 4.5" /></>),
  copy: (<><rect x="9" y="9" width="11" height="11" rx="2" /><path d="M15 9V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h3" /></>),
  check: <path d="m5 12.5 4.5 4.5L19 7.5" />,
  "check-circle": (<><circle cx="12" cy="12" r="9" /><path d="m8.2 12.4 2.7 2.7 5-5.8" /></>),
  x: <path d="m6 6 12 12M18 6 6 18" />,
  "x-circle": (<><circle cx="12" cy="12" r="9" /><path d="m9 9 6 6M15 9l-6 6" /></>),
  "dash-circle": (<><circle cx="12" cy="12" r="9" /><path d="M8.5 12h7" /></>),
  alert: (<><path d="M10.3 4.6 2.9 17.5a2 2 0 0 0 1.7 3h14.8a2 2 0 0 0 1.7-3L13.7 4.6a2 2 0 0 0-3.4 0Z" /><path d="M12 9.5v4" />{dot(12, 17)}</>),
  info: (<><circle cx="12" cy="12" r="9" /><path d="M12 11v5" />{dot(12, 7.9)}</>),
  help: (<><circle cx="12" cy="12" r="9" /><path d="M9.6 9.6a2.5 2.5 0 1 1 3.5 2.3c-.7.4-1.1.9-1.1 1.7" />{dot(12, 16.9)}</>),
  "arrow-right": <path d="M4.5 12h15m-6-6 6 6-6 6" />,
  "arrow-left": <path d="M19.5 12h-15m6-6-6 6 6 6" />,
  "arrow-up": <path d="M12 19.5v-15m-6 6 6-6 6 6" />,
  "arrow-down": <path d="M12 4.5v15m-6-6 6 6 6-6" />,
  "chevron-right": <path d="m9 5.5 6.5 6.5L9 18.5" />,
  "chevron-left": <path d="M15 5.5 8.5 12l6.5 6.5" />,
  "chevron-up": <path d="m5.5 15 6.5-6.5 6.5 6.5" />,
  "chevron-down": <path d="m5.5 9 6.5 6.5L18.5 9" />,
  "external-link": <path d="M14 4h6v6m0-6-9 9m7 1v4a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4" />,
  clock: (<><circle cx="12" cy="12" r="9" /><path d="M12 7v5l3 2" /></>),
  hash: <path d="M5 9h15M4 15h15M10 4 8 20m8-16-2 16" />,
  layers: <path d="m12 3 9 4.5-9 4.5-9-4.5ZM3 12l9 4.5 9-4.5M3 16.5l9 4.5 9-4.5" />,
  cube: <path d="m12 3 8 4.5v9L12 21l-8-4.5v-9ZM4 7.5l8 4.5 8-4.5M12 12v9" />,
  "shield-check": <path d="M12 3 4.5 6v5.5c0 4.5 3 8 7.5 9.5 4.5-1.5 7.5-5 7.5-9.5V6ZM9 12l2.2 2.2L15.5 10" />,
  wallet: (<><path d="M20 9.5V8a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-1.5" /><path d="M20 11.5h-4a2 2 0 0 0 0 4h4Z" /></>),
  send: <path d="M21 3 10.5 13.5M21 3l-6.5 18-4-7.5L3 9.5Z" />,
  receive: <path d="M17.5 6.5l-11 11m0-8v8h8" />,
  download: <path d="M12 4v11m-4.5-4.5L12 15l4.5-4.5M4.5 19.5h15" />,
  upload: <path d="M12 15V4m-4.5 4.5L12 4l4.5 4.5M4.5 19.5h15" />,
  settings: (<><path d="M4 7h9m4 0h3M4 12h3m4 0h9M4 17h11m4 0h1" /><circle cx="15" cy="7" r="2" /><circle cx="9" cy="12" r="2" /><circle cx="17" cy="17" r="2" /></>),
  menu: <path d="M4 7h16M4 12h16M4 17h16" />,
  sun: (<><circle cx="12" cy="12" r="3.8" /><path d="M12 3v2m0 14v2M3 12h2m14 0h2M5.6 5.6 7 7m10 10 1.4 1.4M5.6 18.4 7 17M17 7l1.4-1.4" /></>),
  moon: <path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5Z" />,
  cpu: (<><rect x="7" y="7" width="10" height="10" rx="1.5" /><path d="M9.5 3v4m5-4v4m-5 10v4m5-4v4M3 9.5h4m-4 5h4m10-5h4m-4 5h4" /></>),
  activity: <path d="M3 12h4l3-7 4 14 3-7h4" />,
  filter: <path d="M4 5h16l-6 7.5V19l-4 2v-8.5Z" />,
  sort: <path d="M8 4v16m-3.5-3.5L8 20l3.5-3.5M16 20V4m-3.5 3.5L16 4l3.5 3.5" />,
  refresh: <path d="M20 11a8 8 0 0 0-14-4.5L4 9m0-5v5h5m-5 2a8 8 0 0 0 14 4.5L20 15m0 5v-5h-5" />,
  lock: (<><rect x="5" y="11" width="14" height="9.5" rx="2" /><path d="M8 11V8a4 4 0 0 1 8 0v3" /></>),
  eye: (<><path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12Z" /><circle cx="12" cy="12" r="3" /></>),
  "eye-off": <path d="M4 4l16 16M9.9 5.8A9 9 0 0 1 12 5.5c6 0 9.5 6.5 9.5 6.5a16 16 0 0 1-2.6 3.4M6.3 7.7A15 15 0 0 0 2.5 12S6 18.5 12 18.5a9 9 0 0 0 3.7-.8M10 10a3 3 0 0 0 4 4" />,
  plus: <path d="M12 5v14M5 12h14" />,
  minus: <path d="M5 12h14" />,
  more: (<><circle cx="5.5" cy="12" r="1.3" fill="currentColor" stroke="none" /><circle cx="12" cy="12" r="1.3" fill="currentColor" stroke="none" /><circle cx="18.5" cy="12" r="1.3" fill="currentColor" stroke="none" /></>),
  link: <path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1" />,
  loader: <path d="M12 3a9 9 0 1 0 9 9" />,
  trash: <path d="M4 7h16M9 7V4.5h6V7m-8.5 0 1 13h9l1-13M10 11v5m4-5v5" />,
  inbox: <path d="m3.5 13.5L6 5h12l2.5 8.5m-17 0V19h17v-5.5h-5l-1 2.5h-5l-1-2.5Z" />,
} satisfies Record<string, ReactNode>;

export type IconName = keyof typeof PATHS;
export const ICON_NAMES = Object.keys(PATHS) as IconName[];
export type IconSize = 16 | 20 | 24;

export interface IconProps extends Omit<SVGProps<SVGSVGElement>, "name" | "children"> {
  name: IconName;
  /** Rendered size in px; the stroke stays 1.5 px. */
  size?: IconSize;
  /** Accessible name. Without it the icon is hidden from assistive technology. */
  label?: string;
}

export function Icon({ name, size = 20, label, className, ...rest }: IconProps) {
  return (
    <svg
      {...rest}
      className={className ? `swn-icon ${className}` : "swn-icon"}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={(1.5 * 24) / size}
      strokeLinecap="round"
      strokeLinejoin="round"
      role={label ? "img" : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
      focusable="false"
    >
      {PATHS[name]}
    </svg>
  );
}
