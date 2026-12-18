"use client";
// Error state (§17.1): what happened, what to do, a retry and a support code. Offline is told apart from a failure.
import { useEffect, useState } from "react";

import { ErrorState } from "@swanomaly/ui/components";

export default function ErrorPage({ error, reset }: { error: Error & { digest?: string }; reset: () => void }) {
  const [offline, setOffline] = useState(false);
  useEffect(() => {
    setOffline(!navigator.onLine);
  }, []);
  return (
    <div className="ex-main ex-center">
      <h1 className="sr-only">Something went wrong</h1>
      <ErrorState
        title={offline ? "You are offline" : "The chain data did not load"}
        headingLevel={2}
        reference={error.digest ?? "unknown"}
        actions={
          <button type="button" onClick={reset} className="swn-btn" data-variant="primary" data-size="md">
            <span className="swn-btn__label">Try again</span>
          </button>
        }
      >
        {offline ? "Check your connection. Nothing is shown rather than a guess; the page loads again when you are back online." : "The explorer could not reach the public API. Try again in a moment."}
      </ErrorState>
    </div>
  );
}
