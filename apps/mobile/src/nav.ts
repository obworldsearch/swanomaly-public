// Where the person is: one of five tabs, optionally with a full-screen flow on top (send, receive, one payment). Pure, so
// the rules of going back are tested without a screen.
export const TABS = ["Home", "Activity", "Rigs", "Explore", "Settings"] as const;
export type Tab = (typeof TABS)[number];
export type Flow = { kind: "send" } | { kind: "receive" } | { kind: "tx"; id: string };
export interface Place {
  tab: Tab;
  flow: Flow | null;
  /** The tab a flow was opened from, where Back returns. */
  from: Tab | null;
}
export type Move = { type: "tab"; tab: Tab } | { type: "open"; flow: Flow } | { type: "back" };

export const START: Place = { tab: "Home", flow: null, from: null };

export function move(p: Place, m: Move): Place {
  switch (m.type) {
    case "tab":
      return { tab: m.tab, flow: null, from: null };
    case "open":
      return { tab: p.tab, flow: m.flow, from: p.tab };
    case "back":
      return { tab: p.from ?? p.tab, flow: null, from: null };
  }
}

