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

  it('renders edge-kind chips, inferred toggle, and hides Reset when no filter is active', () => {
    const html = renderToStaticMarkup(
      <EdgeFilterBar
        kinds={['calls', 'imports', 'writes']}
        hiddenKinds={new Set()}
        showInferred={true}
        onToggleKind={vi.fn()}
        onToggleInferred={vi.fn()}
        onReset={vi.fn()}
      />,
    );

    expect(html).toContain('role="toolbar"');
    expect(html).toContain('aria-label="Edge filters"');
    expect(html).toContain('calls');
    expect(html).toContain('imports');
    expect(html).toContain('writes');
    expect(html).toContain('Inferred');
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
    expect(html).toContain('Show imports edges');
    expect(html).toContain('Show inferred edges');
    expect(html).toContain('arch-edge-filter-reset');
    expect(html).toContain('Reset');
  });
});
