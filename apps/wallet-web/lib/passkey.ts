// Passkeys with the WebAuthn PRF extension (§17.2): the authenticator returns 32 bytes bound to the
// credential and a salt; the vault key is derived from them. Browsers or authenticators without PRF
// fall back to a password.

const RP_NAME = "Swanomaly Wallet";

const b64url = (b: Uint8Array) => btoa(String.fromCharCode(...b)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
const unb64url = (s: string) => Uint8Array.from(atob(s.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));

interface PrfResults {
  prf?: { enabled?: boolean; results?: { first?: ArrayBuffer } };
}

/** Whether this browser can create a platform passkey at all (PRF support shows only on use). */
export async function passkeysAvailable(): Promise<boolean> {
  if (typeof PublicKeyCredential === "undefined") return false;
  try {
    return await PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable();
  } catch {
    return false;
  }
}

async function evaluate(credentialId: Uint8Array, salt: Uint8Array): Promise<Uint8Array> {
  const cred = (await navigator.credentials.get({
    publicKey: {
      challenge: crypto.getRandomValues(new Uint8Array(32)),
      allowCredentials: [{ type: "public-key", id: credentialId as BufferSource }],
      userVerification: "required",
      extensions: { prf: { eval: { first: salt as BufferSource } } } as AuthenticationExtensionsClientInputs,
    },
  })) as PublicKeyCredential | null;
  const first = (cred?.getClientExtensionResults() as PrfResults | undefined)?.prf?.results?.first;
  if (!first) throw new Error("this passkey does not support the PRF extension; use a password instead");
  return new Uint8Array(first);
}

/** Creates a passkey and returns its id and the PRF output for `salt`. */
export async function createPasskey(salt: Uint8Array): Promise<{ credentialId: string; prf: Uint8Array }> {
  const cred = (await navigator.credentials.create({
    publicKey: {
      rp: { name: RP_NAME },
      user: { id: crypto.getRandomValues(new Uint8Array(16)), name: "Swanomaly wallet", displayName: "Swanomaly wallet" },
      challenge: crypto.getRandomValues(new Uint8Array(32)),
      pubKeyCredParams: [
        { type: "public-key", alg: -8 },
        { type: "public-key", alg: -7 },
      ],
      authenticatorSelection: { residentKey: "preferred", userVerification: "required" },
      extensions: { prf: {} } as AuthenticationExtensionsClientInputs,
    },
  })) as PublicKeyCredential | null;
  if (!cred) throw new Error("no passkey was created");
  if (!(cred.getClientExtensionResults() as PrfResults).prf?.enabled) {
    throw new Error("this passkey does not support the PRF extension; use a password instead");
  }
  const id = new Uint8Array(cred.rawId);
  return { credentialId: b64url(id), prf: await evaluate(id, salt) };
}

/** The PRF output of an existing passkey. */
export function passkeyPrf(credentialId: string, salt: Uint8Array): Promise<Uint8Array> {
  return evaluate(unb64url(credentialId), salt);
}
