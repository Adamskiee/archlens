import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { WatchActivity } from '../api/tauri';
import { WatchActivityStrip } from './WatchActivityStrip';

function makeActivity(overrides: Partial<WatchActivity> = {}): WatchActivity {
  return {
    timestamp_ms: 1_000_000,
    changes: [{ id: 'action:CreateOrder', label: 'CreateOrder', change: 'modified' }],
    impacted_count: 3,
    impacted_node_ids: ['route:POST /orders'],
    ...overrides,
  };
}

describe('WatchActivityStrip', () => {
  it('renders nothing when watch mode is inactive or there are no entries', () => {
    expect(
      renderToStaticMarkup(
        <WatchActivityStrip active={false} entries={[makeActivity()]} onFocusNode={vi.fn()} />,
      ),
    ).toBe('');

    expect(
      renderToStaticMarkup(
        <WatchActivityStrip active={true} entries={[]} onFocusNode={vi.fn()} />,
      ),
    ).toBe('');
  });

  it('renders a compact live summary button for the latest non-removed node', () => {
    const html = renderToStaticMarkup(
      <WatchActivityStrip
        active={true}
        entries={[makeActivity()]}
        nowMs={1_012_000}
        onFocusNode={vi.fn()}
      />,
    );
    expect(html).toContain('Live');
    expect(html).toContain('12s ago: CreateOrder modified · 3 dependents impacted');
    expect(html).toContain('title="Focus CreateOrder"');
    expect(html).toContain('arch-watch-strip-summary--btn');
  });

  it('renders non-interactive summary text when all changes in the batch are removals', () => {
    const removedOnly = makeActivity({
      changes: [{ id: 'job:LegacySync', label: 'LegacySync', change: 'removed' }],
      impacted_count: 0,
    });
    const html = renderToStaticMarkup(
      <WatchActivityStrip
        active={true}
        entries={[removedOnly]}
        nowMs={1_005_000}
        onFocusNode={vi.fn()}
      />,
    );
    expect(html).toContain('5s ago: LegacySync removed');
    expect(html).not.toContain('arch-watch-strip-summary--btn');
  });

  it('invokes onFocusNode when the summary button is clicked and expands history log', async () => {
    const onFocusNode = vi.fn();

    vi.resetModules();
    vi.doMock('react', async () => {
      const actual = await vi.importActual<typeof import('react')>('react');
      return {
        ...actual,
        useState: () => [true, vi.fn()],
      };
    });
    const { WatchActivityStrip: ExpandedStrip } = await import('./WatchActivityStrip');
    const entries = [
      makeActivity({ timestamp_ms: 1_000_000 }),
      makeActivity({
        timestamp_ms: 990_000,
        changes: [{ id: 'model:Order', label: 'Order', change: 'added' }],
        impacted_count: 0,
      }),
    ];

    const tree = ExpandedStrip({
      active: true,
      entries,
      nowMs: 1_012_000,
      onFocusNode,
    });
    expect(tree).not.toBeNull();
    const row = (tree as { props: { children: Array<{ props: { children: Array<{ props?: { onClick?: () => void; title?: string } } | null> } }> } }).props.children[0];
    const summaryButton = row.props.children.find(
      (child) => child?.props?.title === 'Focus CreateOrder',
    );
    expect(summaryButton?.props?.onClick).toBeTypeOf('function');
    summaryButton?.props?.onClick?.();
    expect(onFocusNode).toHaveBeenCalledWith('action:CreateOrder');

    const html = renderToStaticMarkup(
      <ExpandedStrip
        active={true}
        entries={entries}
        nowMs={1_012_000}
        onFocusNode={onFocusNode}
      />,
    );
    expect(html).toContain('aria-expanded="true"');
    expect(html).toContain('Hide log');
    expect(html).toContain('22s ago: Order added');
    vi.doUnmock('react');
  });
});
