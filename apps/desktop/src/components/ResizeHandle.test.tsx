import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import {
  COLLAPSE_DRAG_THRESHOLD,
  RESIZE_KEY_STEP,
  RESIZE_KEY_STEP_LARGE,
  ResizeHandle,
  computeKeyboardResize,
  computePointerResize,
  shouldCollapseOnPointerDrag,
} from './ResizeHandle';

describe('ResizeHandle', () => {
  it('renders accessible separator markup with ARIA attributes and tabIndex', () => {
    const html = renderToStaticMarkup(
      <ResizeHandle
        orientation="vertical"
        label="Resize sidebar"
        value={268}
        min={200}
        max={480}
        defaultValue={268}
        onChange={vi.fn()}
        onReset={vi.fn()}
      />,
    );

    expect(html).toContain('role="separator"');
    expect(html).toContain('aria-orientation="vertical"');
    expect(html).toContain('aria-label="Resize sidebar"');
    expect(html).toContain('aria-valuenow="268"');
    expect(html).toContain('aria-valuemin="200"');
    expect(html).toContain('aria-valuemax="480"');
    expect(html).toContain('tabindex="0"');
    expect(html).toContain('arch-resize-handle--vertical');
  });

  it('renders horizontal class and orientation for bottom panel splitter', () => {
    const html = renderToStaticMarkup(
      <ResizeHandle
        orientation="horizontal"
        label="Resize bottom panel"
        value={210}
        min={120}
        max={400}
        defaultValue={210}
        invertDelta
        onChange={vi.fn()}
        onReset={vi.fn()}
      />,
    );

    expect(html).toContain('aria-orientation="horizontal"');
    expect(html).toContain('aria-label="Resize bottom panel"');
    expect(html).toContain('arch-resize-handle--horizontal');
  });

  it('computes clamped pointer drag deltas for normal and inverted axes', () => {
    const bounds = { min: 200, max: 480, default: 268 };
    expect(computePointerResize(268, 100, 140, bounds, false)).toBe(308);
    expect(computePointerResize(268, 100, 50, bounds, false)).toBe(218);
    expect(computePointerResize(268, 100, 500, bounds, false)).toBe(480);
    expect(computePointerResize(268, 100, -100, bounds, false)).toBe(200);

    // Inverted (right inspector / bottom panel): dragging left or up increases size.
    expect(computePointerResize(340, 800, 750, { min: 260, max: 600, default: 340 }, true)).toBe(390);
    expect(computePointerResize(340, 800, 850, { min: 260, max: 600, default: 340 }, true)).toBe(290);
  });

  it('computes vertical keyboard steps, shift steps, Home, and End respecting invertDelta', () => {
    const bounds = { min: 200, max: 480, default: 268 };
    expect(computeKeyboardResize('ArrowRight', false, 'vertical', 268, bounds, false)).toBe(
      268 + RESIZE_KEY_STEP,
    );
    expect(computeKeyboardResize('ArrowLeft', false, 'vertical', 268, bounds, false)).toBe(
      268 - RESIZE_KEY_STEP,
    );
    expect(computeKeyboardResize('ArrowRight', true, 'vertical', 268, bounds, false)).toBe(
      268 + RESIZE_KEY_STEP_LARGE,
    );
    expect(computeKeyboardResize('ArrowLeft', true, 'vertical', 268, bounds, false)).toBe(
      268 - RESIZE_KEY_STEP_LARGE,
    );

    // Inverted vertical (right inspector): ArrowLeft increases width.
    expect(computeKeyboardResize('ArrowLeft', false, 'vertical', 340, { min: 260, max: 600, default: 340 }, true)).toBe(
      340 + RESIZE_KEY_STEP,
    );
    expect(computeKeyboardResize('ArrowRight', false, 'vertical', 340, { min: 260, max: 600, default: 340 }, true)).toBe(
      340 - RESIZE_KEY_STEP,
    );

    expect(computeKeyboardResize('Home', false, 'vertical', 268, bounds, false)).toBe(200);
    expect(computeKeyboardResize('End', false, 'vertical', 268, bounds, false)).toBe(480);
    expect(computeKeyboardResize('ArrowUp', false, 'vertical', 268, bounds, false)).toBeNull();
  });

  it('computes horizontal keyboard steps, shift steps, Home, and End respecting invertDelta', () => {
    const bounds = { min: 120, max: 400, default: 210 };
    expect(computeKeyboardResize('ArrowDown', false, 'horizontal', 210, bounds, false)).toBe(
      210 + RESIZE_KEY_STEP,
    );
    expect(computeKeyboardResize('ArrowUp', false, 'horizontal', 210, bounds, false)).toBe(
      210 - RESIZE_KEY_STEP,
    );

    // Inverted horizontal (bottom panel): ArrowUp increases height.
    expect(computeKeyboardResize('ArrowUp', false, 'horizontal', 210, bounds, true)).toBe(
      210 + RESIZE_KEY_STEP,
    );
    expect(computeKeyboardResize('ArrowDown', true, 'horizontal', 210, bounds, true)).toBe(
      210 - RESIZE_KEY_STEP_LARGE,
    );

    expect(computeKeyboardResize('Home', false, 'horizontal', 210, bounds, true)).toBe(120);
    expect(computeKeyboardResize('End', false, 'horizontal', 210, bounds, true)).toBe(400);
    expect(computeKeyboardResize('ArrowLeft', false, 'horizontal', 210, bounds, true)).toBeNull();
  });

  it('detects when dragging past the minimum should collapse the panel', () => {
    // Bottom panel (invertDelta=true): dragging downward increases clientY.
    const startSize = 210;
    const min = 120;
    const startY = 690;

    // Right at min (height 120) -> do not collapse yet.
    expect(
      shouldCollapseOnPointerDrag(startSize, startY, startY + 90, min, COLLAPSE_DRAG_THRESHOLD, true),
    ).toBe(false);

    // Just before threshold (height 81) -> do not collapse yet.
    expect(
      shouldCollapseOnPointerDrag(startSize, startY, startY + 129, min, COLLAPSE_DRAG_THRESHOLD, true),
    ).toBe(false);

    // At threshold (height 80, i.e. 40px below min) -> collapse.
    expect(
      shouldCollapseOnPointerDrag(startSize, startY, startY + 130, min, COLLAPSE_DRAG_THRESHOLD, true),
    ).toBe(true);

    // Past threshold -> collapse.
    expect(
      shouldCollapseOnPointerDrag(startSize, startY, startY + 200, min, COLLAPSE_DRAG_THRESHOLD, true),
    ).toBe(true);

    // Left sidebar (invertDelta=false): dragging left decreases clientX.
    expect(shouldCollapseOnPointerDrag(268, 268, 160, 200, COLLAPSE_DRAG_THRESHOLD, false)).toBe(
      true,
    );
    expect(shouldCollapseOnPointerDrag(268, 268, 161, 200, COLLAPSE_DRAG_THRESHOLD, false)).toBe(
      false,
    );

    // Right inspector (invertDelta=true): dragging right increases clientX.
    expect(shouldCollapseOnPointerDrag(340, 1100, 1220, 260, COLLAPSE_DRAG_THRESHOLD, true)).toBe(
      true,
    );
    expect(shouldCollapseOnPointerDrag(340, 1100, 1219, 260, COLLAPSE_DRAG_THRESHOLD, true)).toBe(
      false,
    );
  });
});
