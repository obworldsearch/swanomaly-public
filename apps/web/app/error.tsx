"use client";
// Error state (§17.1): what happened in one sentence, a retry, a way out, and a support code. No raw exception text.
import Link from "next/link";

import { PageArt } from "@/components/PageArt";

export default function ErrorPage({ error, reset }: { error: Error & { digest?: string }; reset: () => void }) {
  return (
    <section role="alert" className="state-page phero grain vignette" aria-labelledby="err-title">
      <PageArt seed={500} />
      <div className="wrap phero-inner">
        <p className="state-code">Error</p>
        <h1 id="err-title" className="t-page">
          Something went wrong
        </h1>
        <p className="t-lead">This page could not be shown, perhaps because the chain data did not answer. Try again in a moment.</p>
        <div className="actions">
          <button type="button" onClick={reset} className="swn-btn" data-variant="primary" data-size="lg">
            <span className="swn-btn__label">Try again</span>
          </button>
          <Link href="/" className="swn-btn" data-variant="secondary" data-size="lg">
            <span className="swn-btn__label">Back to the home page</span>
          </Link>
        </div>
        <p className="state-code">Support code: {error.digest ?? "unknown"}</p>
      </div>
    </section>
  );
}
