// Unknown address. Next's built-in page carries inline styles, which the content security policy refuses.
import Link from "next/link";

import { Gate } from "../components/Frame.tsx";

export default function NotFound() {
  return (
    <Gate>
      <h1 className="v-h1 is-sm">Page not found</h1>
      <p className="v-lede">This wallet has a single page.</p>
      <p className="v-btns">
        <Link className="v-btn is-primary" href="/">
          Open the wallet
        </Link>
      </p>
    </Gate>
  );
}
