import { isValidElement, type ReactElement, type ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { LargeGraphPrompt } from './LargeGraphPrompt';

function collectButtons(node: ReactNode, results: Array<ReactElement<Record<string, unknown>>> = []) {
  if (Array.isArray(node)) {
    for (const child of node) {
      collectButtons(child, results);
    }
    return results;
  }
  if (!isValidElement<Record<string, unknown>>(node)) {
    return results;
  }
  if (node.type === 'button') {
    results.push(node);
  }
  if (node.props.children) {
    collectButtons(node.props.children as ReactNode, results);
  }
  return results;
}

describe('LargeGraphPrompt', () => {
  it('renders nothing when closed', () => {
    const html = renderToStaticMarkup(
      <LargeGraphPrompt
        open={false}
        totalNodeCount={340}
        revealedNodeCount={80}
        remainingClusterCount={4}
        onRevealBatch={vi.fn()}
        onExpandAll={vi.fn()}
        onDismiss={vi.fn()}
      />,
    );
    expect(html).toBe('');
  });

  it('renders total and revealed counts, performance warning, and action buttons', () => {
    const html = renderToStaticMarkup(
      <LargeGraphPrompt
        open
        totalNodeCount={340}
        revealedNodeCount={80}
        remainingClusterCount={4}
        onRevealBatch={vi.fn()}
        onExpandAll={vi.fn()}
        onDismiss={vi.fn()}
      />,
    );

    expect(html).toContain('role="region"');
    expect(html).toContain('340');
    expect(html).toContain('80');
    expect(html).toMatch(/performance|slow/i);
    expect(html).toContain('Reveal Next Batch');
    expect(html).toContain('Expand All Anyway');
    expect(html).toContain('Dismiss');
  });

  it('invokes callbacks for Reveal Next Batch, Expand All Anyway, and Dismiss', () => {
    const onRevealBatch = vi.fn();
    const onExpandAll = vi.fn();
    const onDismiss = vi.fn();

    const tree = LargeGraphPrompt({
      open: true,
      totalNodeCount: 340,
      revealedNodeCount: 80,
      remainingClusterCount: 4,
      onRevealBatch,
      onExpandAll,
      onDismiss,
    });
    const buttons = collectButtons(tree);

    const findByLabel = (label: string) =>
      buttons.find((btn) => String(btn.props.children).includes(label));

    const revealBtn = findByLabel('Reveal Next Batch');
    const expandAllBtn = findByLabel('Expand All Anyway');
    const dismissBtn = findByLabel('Dismiss');

    expect(revealBtn).toBeDefined();
    expect(expandAllBtn).toBeDefined();
    expect(dismissBtn).toBeDefined();

    (revealBtn?.props.onClick as () => void)();
    (expandAllBtn?.props.onClick as () => void)();
    (dismissBtn?.props.onClick as () => void)();

    expect(onRevealBatch).toHaveBeenCalledTimes(1);
    expect(onExpandAll).toHaveBeenCalledTimes(1);
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it('disables Reveal Next Batch when no collapsed clusters remain', () => {
    const html = renderToStaticMarkup(
      <LargeGraphPrompt
        open
        totalNodeCount={340}
        revealedNodeCount={340}
        remainingClusterCount={0}
        onRevealBatch={vi.fn()}
        onExpandAll={vi.fn()}
        onDismiss={vi.fn()}
      />,
    );

    expect(html).toMatch(/<button[^>]*disabled=""[^>]*>Reveal Next Batch<\/button>/);
  });
});
