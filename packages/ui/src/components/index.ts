// Core component library (premium direction, phase 2). Styles: "@swanomaly/ui/components.css", after
// the design-token CSS. Stateful components are client components; the rest render on the server.
export { Button, IconButton, type ButtonProps, type ButtonVariant, type ControlSize, type IconButtonProps } from "./Button.tsx";
export { Checkbox, Input, Segmented, Select, Switch, type CheckboxProps, type InputProps, type SegmentedOption, type SegmentedProps, type SelectOption, type SelectProps, type ToggleProps } from "./forms.tsx";
export { Tabs, type TabItem, type TabsProps } from "./Tabs.tsx";
export { Tooltip, type TooltipProps } from "./Tooltip.tsx";
export { Dialog, type DialogProps } from "./Dialog.tsx";
export {
  Badge,
  Banner,
  Chip,
  EmptyState,
  ErrorState,
  Skeleton,
  SkeletonGroup,
  Toast,
  ToastRegion,
  type BadgeProps,
  type BadgeTone,
  type BannerProps,
  type ChipProps,
  type ErrorStateProps,
  type SkeletonProps,
  type StateProps,
  type ToastProps,
  type ToastRegionProps,
  type Tone,
} from "./feedback.tsx";
export { Table, type Column, type TableProps } from "./Table.tsx";
export { Sparkline, StatTile, type Delta, type StatTileProps } from "./StatTile.tsx";
export { Hash, type HashProps } from "./Hash.tsx";
export { Amount, LiveIndicator, PROOF_STATES, ProofStatus, type AmountProps, type LiveIndicatorProps, type ProofState, type ProofStatusProps } from "./chain.tsx";
export { Breadcrumb, Pagination, type Crumb, type PaginationProps } from "./nav.tsx";
export { ICON_NAMES, Icon, type IconName, type IconProps, type IconSize } from "./icons.tsx";
export { useCopy } from "./useCopy.ts";
export { amountParts, formatAmount, type AmountParts, type FormatAmountOptions } from "./amount.ts";
export { hashParts, truncateMiddle } from "./hash.ts";
export { ariaSort, compareValues, nextSort, sortRows, type SortDirection, type SortState, type SortValue } from "./table.ts";
export { pageRange, pageSummary, type PageItem } from "./pagination.ts";
export { copyMessage, copyReducer, copyText, COPY_RESET_MS, type CopyState } from "./copy.ts";
export { sparkline, type SparklineGeometry } from "./sparkline.ts";
