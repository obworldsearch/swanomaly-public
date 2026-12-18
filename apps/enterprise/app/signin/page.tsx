// Sign-in (§17.5): single sign-on (SAML or OIDC), passkeys and mandatory multi-factor
// authentication happen at your organisation's identity provider, in front of the portal.
import type { Metadata } from "next";

import { Title } from "@/components/ui";

export const metadata: Metadata = { title: "Sign in" };

export default function SignInPage() {
  return (
    <>
      <Title intro="Swanomaly Enterprise uses your organisation's single sign-on.">Sign in</Title>
      <ol className="list-decimal pl-16 text-14">
        <li>Open the portal from your organisation's single sign-on (SAML or OpenID Connect).</li>
        <li>Confirm with a passkey or your second factor: multi-factor authentication is mandatory.</li>
        <li>If you see this page after signing in, ask your organisation's administrator to add you on the Team screen or through SCIM provisioning.</li>
      </ol>
    </>
  );
}
