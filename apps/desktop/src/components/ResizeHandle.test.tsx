import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import {
  RESIZE_KEY_STEP,
  RESIZE_KEY_STEP_LARGE,
  ResizeHandle,
  computeKeyboardResize,
  computePointerResize,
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
});
