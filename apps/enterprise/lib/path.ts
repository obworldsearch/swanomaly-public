// One piece of an API path or of a portal address, from a value a person typed or an API returned (review 2026-12-19, E-2).

/**
 * An id is a name made of letters, digits, `_`, `-`, `.` and `~`, and nothing else: anything with a slash, a `?`, a `#`, a `%` or a space is
 * refused (a thrown error, not a quiet repair), so that `../../api-clients/x/revoke` never becomes a path to another endpoint that the caller's
 * identity then posts to. `.` and `..` are refused too.
 */
export function segment(id: string): string {
  const s = id.trim();
  if (!/^[A-Za-z0-9._~-]{1,128}$/.test(s) || s === "." || s === "..") throw new Error("the id is not a plain name");
  return s;
}
