"use client";
import { useEffect, useId, useRef, type InputHTMLAttributes, type ReactNode, type SelectHTMLAttributes } from "react";
import { Icon, type IconName } from "./icons.tsx";
import { cx, type ForcedState } from "./util.ts";

/* ---------- Field chrome: label, hint, error ---------- */

interface FieldProps {
  label: string;
  /** Visually hides the label (it stays the accessible name). */
  hideLabel?: boolean;
  optional?: boolean;
  hint?: string;
  /** Says what is wrong and what to do; replaces nothing, so the hint stays. */
  error?: string;
}

function ids(base: string, hint?: string, error?: string) {
  const hintId = hint ? `${base}-hint` : undefined;
  const errorId = error ? `${base}-error` : undefined;
  return { hintId, errorId, describedBy: [hintId, errorId].filter(Boolean).join(" ") || undefined };
}

function FieldFrame({ base, label, hideLabel, optional, hint, error, children, disabled }: FieldProps & { base: string; children: ReactNode; disabled?: boolean }) {
  const { hintId, errorId } = ids(base, hint, error);
  return (
    <div className="swn-field" data-invalid={error ? true : undefined} data-disabled={disabled || undefined}>
      <label className={cx("swn-label", hideLabel && "swn-sr")} htmlFor={base}>
        {label}
        {optional ? <span className="swn-label__opt">Optional</span> : null}
      </label>
      {children}
      {hint ? <p className="swn-hint" id={hintId}>{hint}</p> : null}
      {error ? (
        <p className="swn-error" id={errorId}>
          <Icon name="alert" size={16} />
          <span>{error}</span>
        </p>
      ) : null}
    </div>
  );
}

/* ---------- Input ---------- */

export interface InputProps extends FieldProps, Omit<InputHTMLAttributes<HTMLInputElement>, "size" | "prefix"> {
  size?: "md" | "lg";
  /** Monospace and no spell-check: addresses, hashes, amounts. */
  mono?: boolean;
  startIcon?: IconName;
  /** Short text after the value, for example a unit. */
  suffix?: ReactNode;
  "data-force"?: ForcedState;
}

export function Input({ label, hideLabel, optional, hint, error, size = "md", mono, startIcon, suffix, id, className, "data-force": force, disabled, ...rest }: InputProps) {
  const auto = useId();
  const base = id ?? auto;
  const { describedBy } = ids(base, hint, error);
  return (
    <FieldFrame base={base} label={label} hideLabel={hideLabel} optional={optional} hint={hint} error={error} disabled={disabled}>
      <div className={cx("swn-control", className)} data-size={size} data-force={force}>
        {startIcon ? <Icon name={startIcon} size={16} className="swn-control__icon" /> : null}
        <input
          {...rest}
          id={base}
          disabled={disabled}
          className={cx("swn-input", mono && "swn-input--mono")}
          aria-invalid={error ? true : undefined}
          aria-describedby={describedBy}
          spellCheck={mono ? false : rest.spellCheck}
          autoComplete={mono ? (rest.autoComplete ?? "off") : rest.autoComplete}
        />
        {suffix ? <span className="swn-control__suffix">{suffix}</span> : null}
      </div>
    </FieldFrame>
  );
}

/* ---------- Select (native) ---------- */

export interface SelectOption {
  value: string;
  label: string;
  disabled?: boolean;
}

export interface SelectProps extends FieldProps, Omit<SelectHTMLAttributes<HTMLSelectElement>, "size" | "children"> {
  options: readonly SelectOption[];
  size?: "md" | "lg";
  /** Disabled first option shown until a choice is made. */
  placeholder?: string;
  "data-force"?: ForcedState;
}

export function Select({ label, hideLabel, optional, hint, error, options, size = "md", placeholder, id, className, "data-force": force, disabled, ...rest }: SelectProps) {
  const auto = useId();
  const base = id ?? auto;
  const { describedBy } = ids(base, hint, error);
  const placeholderSelected = placeholder && rest.value === undefined && rest.defaultValue === undefined;
  return (
    <FieldFrame base={base} label={label} hideLabel={hideLabel} optional={optional} hint={hint} error={error} disabled={disabled}>
      <div className={cx("swn-control swn-control--select", className)} data-size={size} data-force={force}>
        <select
          {...rest}
          id={base}
          disabled={disabled}
          className="swn-input swn-select"
          aria-invalid={error ? true : undefined}
          aria-describedby={describedBy}
          defaultValue={placeholderSelected ? "" : rest.defaultValue}
        >
          {placeholder ? <option value="" disabled>{placeholder}</option> : null}
          {options.map((o) => (
            <option key={o.value} value={o.value} disabled={o.disabled}>{o.label}</option>
          ))}
        </select>
        <Icon name="chevron-down" size={16} className="swn-control__chevron" />
      </div>
    </FieldFrame>
  );
}

/* ---------- Switch and Checkbox (native inputs) ---------- */

export interface ToggleProps extends Omit<InputHTMLAttributes<HTMLInputElement>, "type" | "size" | "children"> {
  label: ReactNode;
  description?: ReactNode;
  "data-force"?: ForcedState;
}

export function Switch({ label, description, className, "data-force": force, disabled, ...rest }: ToggleProps) {
  const base = useId();
  return (
    <label className={cx("swn-toggle swn-switch", className)} data-disabled={disabled || undefined} data-force={force}>
      <span className="swn-switch__box">
        <input {...rest} type="checkbox" role="switch" disabled={disabled} className="swn-native" aria-describedby={description ? `${base}-d` : rest["aria-describedby"]} />
        <span className="swn-switch__track" aria-hidden="true"><span className="swn-switch__thumb" /></span>
      </span>
      <span className="swn-toggle__text">
        <span className="swn-toggle__label">{label}</span>
        {description ? <span className="swn-toggle__desc" id={`${base}-d`}>{description}</span> : null}
      </span>
    </label>
  );
}

export interface CheckboxProps extends ToggleProps {
  indeterminate?: boolean;
}

export function Checkbox({ label, description, indeterminate, className, "data-force": force, disabled, ...rest }: CheckboxProps) {
  const base = useId();
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (ref.current) ref.current.indeterminate = Boolean(indeterminate);
  }, [indeterminate]);
  return (
    <label className={cx("swn-toggle swn-check", className)} data-disabled={disabled || undefined} data-indeterminate={indeterminate || undefined} data-force={force}>
      <span className="swn-check__box">
        <input {...rest} ref={ref} type="checkbox" disabled={disabled} className="swn-native" aria-describedby={description ? `${base}-d` : rest["aria-describedby"]} />
        <span className="swn-check__mark" aria-hidden="true">
          <Icon name="check" size={16} className="swn-check__tick" />
          <Icon name="minus" size={16} className="swn-check__dash" />
        </span>
      </span>
      <span className="swn-toggle__text">
        <span className="swn-toggle__label">{label}</span>
        {description ? <span className="swn-toggle__desc" id={`${base}-d`}>{description}</span> : null}
      </span>
    </label>
  );
}

/* ---------- Segmented control (native radios) ---------- */

export interface SegmentedOption {
  value: string;
  label: string;
  icon?: IconName;
  disabled?: boolean;
}

export interface SegmentedProps {
  /** Names the group for assistive technology. */
  label: string;
  options: readonly SegmentedOption[];
  value?: string;
  defaultValue?: string;
  onChange?: (value: string) => void;
  name?: string;
  size?: "sm" | "md";
  className?: string;
  "data-force"?: ForcedState;
}

export function Segmented({ label, options, value, defaultValue, onChange, name, size = "md", className, "data-force": force }: SegmentedProps) {
  const auto = useId();
  const group = name ?? auto;
  const controlled = value !== undefined;
  const initial = defaultValue ?? options.find((o) => !o.disabled)?.value;
  return (
    <fieldset className={cx("swn-segmented", className)} data-size={size} data-force={force}>
      <legend className="swn-sr">{label}</legend>
      {options.map((o) => (
        <label key={o.value} className="swn-segmented__item" data-disabled={o.disabled || undefined}>
          <input
            type="radio"
            name={group}
            value={o.value}
            className="swn-native"
            disabled={o.disabled}
            checked={controlled ? value === o.value : undefined}
            defaultChecked={controlled ? undefined : initial === o.value}
            onChange={() => onChange?.(o.value)}
          />
          <span className="swn-segmented__label">
            {o.icon ? <Icon name={o.icon} size={16} /> : null}
            {o.label}
          </span>
        </label>
      ))}
    </fieldset>
  );
}
