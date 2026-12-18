"use client";
import { useId, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Icon, type IconName } from "./icons.tsx";
import { cx } from "./util.ts";

export interface TabItem {
  id: string;
  label: string;
  panel: ReactNode;
  /** A small figure after the label, for example a count. */
  count?: string;
  icon?: IconName;
  disabled?: boolean;
}

export interface TabsProps {
  /** Names the tab list for assistive technology. */
  label: string;
  items: readonly TabItem[];
  value?: string;
  defaultValue?: string;
  onValueChange?: (id: string) => void;
  className?: string;
}

/** Automatic activation: arrow keys move focus and select, Home and End jump to the ends. */
export function Tabs({ label, items, value, defaultValue, onValueChange, className }: TabsProps) {
  const base = useId();
  const [inner, setInner] = useState(defaultValue ?? items.find((i) => !i.disabled)?.id ?? "");
  const current = value ?? inner;
  const list = useRef<HTMLDivElement>(null);
  const select = (id: string) => {
    setInner(id);
    onValueChange?.(id);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const enabled = items.filter((i) => !i.disabled);
    const at = enabled.findIndex((i) => i.id === current);
    let next = -1;
    if (e.key === "ArrowRight") next = (at + 1) % enabled.length;
    else if (e.key === "ArrowLeft") next = (at - 1 + enabled.length) % enabled.length;
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = enabled.length - 1;
    const target = enabled[next];
    if (!target) return;
    e.preventDefault();
    select(target.id);
    list.current?.querySelector<HTMLElement>(`[data-tab="${CSS.escape(target.id)}"]`)?.focus();
  };
  return (
    <div className={cx("swn-tabs", className)} data-swn-tabs="">
      <div ref={list} className="swn-tabs__list" role="tablist" aria-label={label} onKeyDown={onKeyDown}>
        {items.map((t) => {
          const selected = t.id === current;
          return (
            <button
              key={t.id}
              type="button"
              role="tab"
              id={`${base}-tab-${t.id}`}
              data-tab={t.id}
              className="swn-tab"
              aria-selected={selected}
              aria-controls={`${base}-panel-${t.id}`}
              tabIndex={selected ? 0 : -1}
              disabled={t.disabled}
              onClick={() => select(t.id)}
            >
              {t.icon ? <Icon name={t.icon} size={16} /> : null}
              {t.label}
              {t.count ? <span className="swn-tab__count">{t.count}</span> : null}
            </button>
          );
        })}
      </div>
      {items.map((t) => (
        <div key={t.id} role="tabpanel" id={`${base}-panel-${t.id}`} aria-labelledby={`${base}-tab-${t.id}`} className="swn-tabs__panel" tabIndex={0} hidden={t.id !== current}>
          {t.panel}
        </div>
      ))}
    </div>
  );
}
