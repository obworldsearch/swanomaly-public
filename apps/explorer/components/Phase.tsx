"use client";
// A failed read of the chain, as the moment requires: until the mainnet works no data is expected, so nothing is shown as broken.
import { createContext, useContext, type ReactNode } from "react";

import { EmptyState, ErrorState, type ErrorStateProps } from "@swanomaly/ui/components";
import { NO_DATA } from "@swanomaly/ui/phase";

const Waiting = createContext(false);

export function WaitingProvider({ waiting, children }: { waiting: boolean; children: ReactNode }) {
  return <Waiting.Provider value={waiting}>{children}</Waiting.Provider>;
}

export const useWaiting = (): boolean => useContext(Waiting);

export function LoadError({ reference, ...props }: ErrorStateProps) {
  if (!useWaiting()) return <ErrorState {...props} reference={reference} />;
  const { title: _title, children: _children, icon: _icon, ...rest } = props;
  return (
    <EmptyState {...rest} icon="clock" title={NO_DATA.title}>
      {NO_DATA.body}
    </EmptyState>
  );
}
