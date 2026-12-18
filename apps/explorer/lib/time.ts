// Time words shared by server and browser renderings (no clock of the machine involved).

/** 07:11:09, in UTC: what the server prints until the browser knows the visitor's clock. */
export function clock(unix: number): string {
  return new Date(unix * 1000).toISOString().slice(11, 19);
}

/** "12 s ago", "3 min ago", "2 h ago", "4 d ago". */
export function ago(unix: number, now: number): string {
  const d = Math.max(0, Math.floor(now - unix));
  if (d < 60) return `${d} s ago`;
  if (d < 3600) return `${Math.floor(d / 60)} min ago`;
  if (d < 86400) return `${Math.floor(d / 3600)} h ago`;
  return `${Math.floor(d / 86400)} d ago`;
}

/** 2026-12-12 07:11:09 UTC */
export function utc(unix: number): string {
  return new Date(unix * 1000).toISOString().replace("T", " ").replace(/\.\d+Z$/, " UTC");
}
