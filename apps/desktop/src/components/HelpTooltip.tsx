import {
  cloneElement,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type FocusEvent,
  type KeyboardEvent,
  type MouseEvent,
  type ReactElement,
} from 'react';
import { createPortal } from 'react-dom';

export interface HelpTooltipProps {
  description: string;
  children: ReactElement<Record<string, unknown>>;
  className?: string;
}

interface TooltipCoords {
  top: number;
  left: number;
  placement: 'top' | 'bottom';
}

const VIEWPORT_MARGIN = 8;
const TOOLTIP_GAP = 6;

/**
 * Lightweight WAI-ARIA tooltip wrapper triggered on both hover and keyboard focus.
 * Renders the open tooltip in a `document.body` portal with `position: fixed` so
 * ancestor `overflow: auto/hidden` scroll containers never clip it.
 */
export function HelpTooltip({ description, children, className }: HelpTooltipProps) {
  const tooltipId = useId();
  const anchorRef = useRef<HTMLSpanElement | null>(null);
  const bubbleRef = useRef<HTMLSpanElement | null>(null);
  const [open, setOpen] = useState(false);
  const [coords, setCoords] = useState<TooltipCoords | null>(null);

  const updatePosition = useCallback(() => {
    const anchor = anchorRef.current;
    if (!anchor || typeof window === 'undefined') {
      return;
    }
    const rect = anchor.getBoundingClientRect();
    const bubbleRect = bubbleRef.current?.getBoundingClientRect();
    const bubbleWidth = bubbleRect?.width ?? 240;
    const bubbleHeight = bubbleRect?.height ?? 48;

    const spaceBelow = window.innerHeight - rect.bottom - TOOLTIP_GAP;
    const spaceAbove = rect.top - TOOLTIP_GAP;
    const placement: 'top' | 'bottom' =
      spaceBelow >= bubbleHeight + VIEWPORT_MARGIN || spaceBelow >= spaceAbove ? 'bottom' : 'top';

    const rawTop =
      placement === 'bottom' ? rect.bottom + TOOLTIP_GAP : rect.top - bubbleHeight - TOOLTIP_GAP;
    const top = Math.max(
      VIEWPORT_MARGIN,
      Math.min(rawTop, window.innerHeight - bubbleHeight - VIEWPORT_MARGIN),
    );

    const idealLeft = rect.left + rect.width / 2 - bubbleWidth / 2;
    const left = Math.max(
      VIEWPORT_MARGIN,
      Math.min(idealLeft, window.innerWidth - bubbleWidth - VIEWPORT_MARGIN),
    );

    setCoords({ top, left, placement });
  }, []);

  useLayoutEffect(() => {
    if (!open) {
      setCoords(null);
      return;
    }
    updatePosition();
  }, [open, description, updatePosition]);

  useEffect(() => {
    if (!open || typeof window === 'undefined') {
      return;
    }
    const handleReflow = () => updatePosition();
    window.addEventListener('scroll', handleReflow, true);
    window.addEventListener('resize', handleReflow);
    return () => {
      window.removeEventListener('scroll', handleReflow, true);
      window.removeEventListener('resize', handleReflow);
    };
  }, [open, updatePosition]);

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

  const canPortal = typeof document !== 'undefined';

  const bubble = (
    <span
      ref={bubbleRef}
      id={tooltipId}
      role="tooltip"
      aria-hidden={!open}
      data-placement={coords?.placement ?? 'bottom'}
      className={
        open
          ? 'arch-tooltip-bubble arch-tooltip-bubble--portal arch-tooltip-bubble--open'
          : 'arch-tooltip-bubble arch-tooltip-bubble--portal'
      }
      style={
        coords
          ? { top: `${coords.top}px`, left: `${coords.left}px` }
          : { top: '-9999px', left: '-9999px' }
      }
    >
      {description}
    </span>
  );

  return (
    <span
      ref={anchorRef}
      className={className ? `arch-tooltip-anchor ${className}` : 'arch-tooltip-anchor'}
    >
      {enhancedChild}
      {open && canPortal ? (
        createPortal(bubble, document.body)
      ) : (
        <span id={tooltipId} role="tooltip" aria-hidden="true" className="arch-tooltip-sr-only">
          {description}
        </span>
      )}
    </span>
  );
}
