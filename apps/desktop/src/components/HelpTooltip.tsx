import {
  cloneElement,
  useId,
  useState,
  type FocusEvent,
  type KeyboardEvent,
  type MouseEvent,
  type ReactElement,
} from 'react';

export interface HelpTooltipProps {
  description: string;
  children: ReactElement<Record<string, unknown>>;
  className?: string;
}

/**
 * Lightweight WAI-ARIA tooltip wrapper triggered on both hover and keyboard focus.
 * Links the trigger element to its tooltip via `aria-describedby` and supports `Escape` dismissal.
 */
export function HelpTooltip({ description, children, className }: HelpTooltipProps) {
  const tooltipId = useId();
  const [open, setOpen] = useState(false);

  const existingDescribedBy = children.props['aria-describedby'];
  const describedBy =
    typeof existingDescribedBy === 'string' && existingDescribedBy.length > 0
      ? `${existingDescribedBy} ${tooltipId}`
      : tooltipId;

  const existingOnMouseEnter = children.props.onMouseEnter as
    | ((event: MouseEvent<HTMLElement>) => void)
    | undefined;
  const existingOnMouseLeave = children.props.onMouseLeave as
    | ((event: MouseEvent<HTMLElement>) => void)
    | undefined;
  const existingOnFocus = children.props.onFocus as
    | ((event: FocusEvent<HTMLElement>) => void)
    | undefined;
  const existingOnBlur = children.props.onBlur as
    | ((event: FocusEvent<HTMLElement>) => void)
    | undefined;
  const existingOnKeyDown = children.props.onKeyDown as
    | ((event: KeyboardEvent<HTMLElement>) => void)
    | undefined;

  const enhancedChild = cloneElement(children, {
    'aria-describedby': describedBy,
    onMouseEnter: (event: MouseEvent<HTMLElement>) => {
      setOpen(true);
      existingOnMouseEnter?.(event);
    },
    onMouseLeave: (event: MouseEvent<HTMLElement>) => {
      setOpen(false);
      existingOnMouseLeave?.(event);
    },
    onFocus: (event: FocusEvent<HTMLElement>) => {
      setOpen(true);
      existingOnFocus?.(event);
    },
    onBlur: (event: FocusEvent<HTMLElement>) => {
      setOpen(false);
      existingOnBlur?.(event);
    },
    onKeyDown: (event: KeyboardEvent<HTMLElement>) => {
      if (event.key === 'Escape' && open) {
        setOpen(false);
      }
      existingOnKeyDown?.(event);
    },
  });

  return (
    <span className={className ? `arch-tooltip-anchor ${className}` : 'arch-tooltip-anchor'}>
      {enhancedChild}
      <span
        id={tooltipId}
        role="tooltip"
        aria-hidden={!open}
        className={open ? 'arch-tooltip-bubble arch-tooltip-bubble--open' : 'arch-tooltip-bubble'}
      >
        {description}
      </span>
    </span>
  );
}
