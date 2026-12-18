"use client";
// A form whose server action returns a secret to show once (API client secrets, webhook signing
// secrets). The secret stays in this component's state; it never enters a URL or storage.
import { type ReactNode, useActionState } from "react";

import type { SecretState } from "@/app/actions";

export function SecretForm({
  action,
  submit,
  children,
}: {
  action: (prev: SecretState, fd: FormData) => Promise<SecretState>;
  submit: string;
  children: ReactNode;
}) {
  const [state, run, pending] = useActionState(action, {});
  return (
    <form action={run} className="flex max-w-[60ch] flex-col gap-12">
      {children}
      <button type="submit" className="button self-start" disabled={pending}>
        {submit}
      </button>
      {state.error ? (
        <p role="alert" className="text-14">
          {state.error}
        </p>
      ) : null}
      {state.message ? (
        <p role="status" className="text-14">
          {state.message}
        </p>
      ) : null}
      {state.secret ? (
        <code className="block break-all rounded-sm border border-hairline p-8 font-mono text-14">{state.secret}</code>
      ) : null}
    </form>
  );
}
