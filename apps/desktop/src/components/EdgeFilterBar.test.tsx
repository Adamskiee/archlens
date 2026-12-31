import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { EdgeFilterBar } from './EdgeFilterBar';

describe('EdgeFilterBar', () => {
  it('renders nothing when there are no edge kinds', () => {
    const html = renderToStaticMarkup(
      <EdgeFilterBar
        kinds={[]}
        hiddenKinds={new Set()}
        showInferred={true}
        onToggleKind={vi.fn()}
        onToggleInferred={vi.fn()}
        onReset={vi.fn()}
      />,
    );

    expect(html).toBe('');
  });

  it('renders human-readable edge-kind labels with accessible tooltips and hides Reset when no filter is active', () => {
    const html = renderToStaticMarkup(
      <EdgeFilterBar
        kinds={['route_action', 'calls', 'imports', 'writes']}
        hiddenKinds={new Set()}
        showInferred={true}
        onToggleKind={vi.fn()}
        onToggleInferred={vi.fn()}
        onReset={vi.fn()}
      />,
    );

    expect(html).toContain('role="toolbar"');
    expect(html).toContain('aria-label="Edge filters"');
    expect(html).toContain('Route Action');
    expect(html).not.toContain('>route_action<');
    expect(html).toContain('Calls');
    expect(html).toContain('Imports');
    expect(html).toContain('Writes');
    expect(html).toContain('Inferred');
    expect(html).toContain('role="tooltip"');
    expect(html).toContain('aria-describedby=');
    expect(html).toMatch(/heuristic or indirect/i);
    expect(html).toContain('HTTP route mapping');
    expect(html).not.toContain('arch-edge-filter-reset');
  });

  it('reflects hidden kinds, toggled inferred state, and shows Reset button', () => {
    const html = renderToStaticMarkup(
      <EdgeFilterBar
        kinds={['calls', 'imports']}
        hiddenKinds={new Set(['imports'])}
        showInferred={false}
        onToggleKind={vi.fn()}
        onToggleInferred={vi.fn()}
        onReset={vi.fn()}
      />,
    );

    expect(html).toContain('aria-pressed="true"');
    expect(html).toContain('aria-pressed="false"');
    expect(html).toContain('aria-label="Show Imports edges"');
    expect(html).toContain('aria-label="Show inferred edges"');
    expect(html).toContain('arch-edge-filter-reset');
    expect(html).toContain('Reset');
  });
});
