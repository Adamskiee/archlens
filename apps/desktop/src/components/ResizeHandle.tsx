import {
  useCallback,
  useEffect,
  useRef,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
} from 'react';
import { clampPanelSize, type PanelSizeBounds } from '../utils/preferences';

export const RESIZE_KEY_STEP = 16;
export const RESIZE_KEY_STEP_LARGE = 32;
export const COLLAPSE_DRAG_THRESHOLD = 40;

export interface ResizeHandleProps {
  orientation: 'vertical' | 'horizontal';
  label: string;
  value: number;
  min: number;
  max: number;
  defaultValue: number;
  invertDelta?: boolean;
  collapseThreshold?: number;
  onChange: (nextSize: number) => void;
  onReset: () => void;
  onCollapse?: () => void;
}

interface DragState {
  pointerId: number;
  startCoord: number;
  startSize: number;
}

/** Computes the clamped next panel size for a pointer drag along the splitter axis. */
export function computePointerResize(
  startSize: number,
  startCoord: number,
  currentCoord: number,
  bounds: PanelSizeBounds,
  invertDelta = false,
): number {
  const rawDelta = currentCoord - startCoord;
  const signedDelta = invertDelta ? -rawDelta : rawDelta;
  return clampPanelSize(startSize + signedDelta, bounds);
}

/** Returns true when a pointer drag pushes the panel sufficiently past its minimum to collapse. */
export function shouldCollapseOnPointerDrag(
  startSize: number,
  startCoord: number,
  currentCoord: number,
  min: number,
  threshold = COLLAPSE_DRAG_THRESHOLD,
  invertDelta = false,
): boolean {
  const rawDelta = currentCoord - startCoord;
  const signedDelta = invertDelta ? -rawDelta : rawDelta;
  return startSize + signedDelta <= min - threshold;
}

/** Computes the clamped next panel size for a keyboard event, or null if unhandled. */
export function computeKeyboardResize(
  key: string,
  shiftKey: boolean,
  orientation: 'vertical' | 'horizontal',
  currentValue: number,
  bounds: PanelSizeBounds,
  invertDelta = false,
): number | null {
  if (key === 'Home') {
    return bounds.min;
  }
  if (key === 'End') {
    return bounds.max;
  }

  const step = shiftKey ? RESIZE_KEY_STEP_LARGE : RESIZE_KEY_STEP;
  let direction = 0;
  if (orientation === 'vertical') {
    if (key === 'ArrowRight') {
      direction = 1;
    } else if (key === 'ArrowLeft') {
      direction = -1;
    }
  } else if (key === 'ArrowDown') {
    direction = 1;
  } else if (key === 'ArrowUp') {
    direction = -1;
  }

  if (direction === 0) {
    return null;
  }
  const signedDirection = invertDelta ? -direction : direction;
  return clampPanelSize(currentValue + signedDirection * step, bounds);
}

function setBodyResizing(active: boolean, orientation: 'vertical' | 'horizontal'): void {
  if (typeof document === 'undefined' || !document.body) {
    return;
  }
  const axisClass = orientation === 'vertical' ? 'arch-resizing--col' : 'arch-resizing--row';
  if (active) {
    document.body.classList.add('arch-resizing', axisClass);
  } else {
    document.body.classList.remove('arch-resizing', 'arch-resizing--col', 'arch-resizing--row');
  }
}

/** Accessible pointer and keyboard splitter handle for resizing shell panels. */
export function ResizeHandle({
  orientation,
  label,
  value,
  min,
  max,
  defaultValue,
  invertDelta = false,
  collapseThreshold = COLLAPSE_DRAG_THRESHOLD,
  onChange,
  onReset,
  onCollapse,
}: ResizeHandleProps) {
  const dragStateRef = useRef<DragState | null>(null);
  const bounds: PanelSizeBounds = { min, max, default: defaultValue };

  useEffect(() => {
    return () => {
      if (dragStateRef.current) {
        dragStateRef.current = null;
        setBodyResizing(false, orientation);
      }
    };
  }, [orientation]);

  const stopDrag = useCallback(
    (target: HTMLDivElement | null, pointerId: number) => {
      if (!dragStateRef.current || dragStateRef.current.pointerId !== pointerId) {
        return;
      }
      dragStateRef.current = null;
      setBodyResizing(false, orientation);
      if (target && typeof target.releasePointerCapture === 'function') {
        try {
          if (target.hasPointerCapture?.(pointerId)) {
            target.releasePointerCapture(pointerId);
          }
        } catch {
          // Ignore release errors when capture was already lost.
        }
      }
    },
    [orientation],
  );

  const handlePointerDown = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      if (event.button !== 0) {
        return;
      }
      const startCoord = orientation === 'vertical' ? event.clientX : event.clientY;
      dragStateRef.current = {
        pointerId: event.pointerId,
        startCoord,
        startSize: value,
      };
      setBodyResizing(true, orientation);
      if (typeof event.currentTarget.setPointerCapture === 'function') {
        try {
          event.currentTarget.setPointerCapture(event.pointerId);
        } catch {
          // Ignore pointer capture errors in synthetic test environments.
        }
      }
      event.preventDefault();
    },
    [orientation, value],
  );

  const handlePointerMove = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      const drag = dragStateRef.current;
      if (!drag || drag.pointerId !== event.pointerId) {
        return;
      }
      const currentCoord = orientation === 'vertical' ? event.clientX : event.clientY;
      if (
        onCollapse &&
        shouldCollapseOnPointerDrag(
          drag.startSize,
          drag.startCoord,
          currentCoord,
          min,
          collapseThreshold,
          invertDelta,
        )
      ) {
        stopDrag(event.currentTarget, event.pointerId);
        onCollapse();
        return;
      }
      const next = computePointerResize(
        drag.startSize,
        drag.startCoord,
        currentCoord,
        { min, max, default: defaultValue },
        invertDelta,
      );
      onChange(next);
    },
    [collapseThreshold, defaultValue, invertDelta, max, min, onChange, onCollapse, orientation, stopDrag],
  );

  const handlePointerUp = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      stopDrag(event.currentTarget, event.pointerId);
    },
    [stopDrag],
  );

  const handleKeyDown = useCallback(
    (event: ReactKeyboardEvent<HTMLDivElement>) => {
      const next = computeKeyboardResize(
        event.key,
        event.shiftKey,
        orientation,
        value,
        bounds,
        invertDelta,
      );
      if (next === null) {
        return;
      }
      event.preventDefault();
      onChange(next);
    },
    [bounds.default, bounds.max, bounds.min, invertDelta, onChange, orientation, value],
  );

  const className =
    orientation === 'vertical'
      ? 'arch-resize-handle arch-resize-handle--vertical'
      : 'arch-resize-handle arch-resize-handle--horizontal';

  return (
    <div
      role="separator"
      aria-orientation={orientation}
      aria-label={label}
      aria-valuenow={Math.round(value)}
      aria-valuemin={min}
      aria-valuemax={max}
      tabIndex={0}
      className={className}
      title={`${label} (double-click to reset)`}
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={handlePointerUp}
      onPointerCancel={handlePointerUp}
      onDoubleClick={onReset}
      onKeyDown={handleKeyDown}
    />
  );
}
