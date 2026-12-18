// How to reach the project. The founder fills these in (one line each) or sets the matching environment
// variable on the server (the community links are the project's public ones, set by the founder); a channel left empty is simply not shown, and nothing is invented. A security
// contact is also published in /.well-known/security.txt (RFC 9116) as soon as one is set.

export interface Contact {
  /** General and bug-report email. */
  email: string | null;
  /** Private address for security reports (also used by security.txt). */
  securityEmail: string | null;
  /** Legal, privacy and rights requests. */
  privacyEmail: string | null;
  /** Public invite link of the community server. */
  discord: string | null;
  /** The project's account on X. */
  x: string | null;
}

const pick = (env: string | undefined, fallback: string | null): string | null => (env && env.trim() ? env.trim() : fallback);

export function contact(): Contact {
  return {
    email: pick(process.env.SWANOMALY_CONTACT_EMAIL, null),
    securityEmail: pick(process.env.SWANOMALY_SECURITY_EMAIL, null),
    privacyEmail: pick(process.env.SWANOMALY_PRIVACY_EMAIL, null),
    discord: pick(process.env.SWANOMALY_DISCORD_URL, "https://discord.gg/yku4vp9Kb8"),
    x: pick(process.env.SWANOMALY_X_URL, "https://x.com/SwanomalyHQ"),
  };
}

/** The address a given kind of request should use: the specific one, else the general one, else null. */
export function reach(kind: "security" | "privacy" | "general"): string | null {
  const c = contact();
  if (kind === "security") return c.securityEmail ?? c.email;
  if (kind === "privacy") return c.privacyEmail ?? c.email;
  return c.email;
}
