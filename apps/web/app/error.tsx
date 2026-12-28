"use client";
// Error state (§17.1): what happened in one sentence, a retry, a way out, and a support code. No raw exception text.
import Link from "next/link";

import { Stage } from "@swanomaly/ui/stage";

export default function ErrorPage({ error, reset }: { error: Error & { digest?: string }; reset: () => void }) {
  return (
    <div role="alert">
      <Stage scene={{ kind: "haze" }} size="short">
        <h1 className="v-h1 is-md">Something went wrong</h1>
        <p className="v-lede">This page could not be shown, perhaps because the chain data did not answer. Try again in a moment.</p>
        <div className="v-btns">
          <button type="button" onClick={reset} className="v-btn is-primary">
            Try again
          </button>
          <Link href="/" className="v-btn">
            Back to the home page
          </Link>
        </div>
        <p className="v-small v-faint v-gap-s">Support code: {error.digest ?? "unknown"}</p>
      </Stage>
    </div>
  );
}
