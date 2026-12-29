import { isValidElement, type ReactElement, type ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { SearchModal } from './SearchModal';
import type { SearchNodeResult } from '../api/tauri';

const sampleResults: SearchNodeResult[] = [
  {
    id: 'action:CreateOrder',
    label: 'CreateOrder',
    layer: 'action',
    parent_cluster_id: 'domain:orders',
    file: 'app/Actions/CreateOrder.php',
    line: 8,
  },
];

function findElement(
  node: ReactNode,
  predicate: (el: ReactElement<Record<string, unknown>>) => boolean,
): ReactElement<Record<string, unknown>> | null {
  if (Array.isArray(node)) {
    for (const item of node) {
      const found = findElement(item, predicate);
      if (found) {
        return found;
      }
    }
    return null;
  }
  if (!isValidElement<Record<string, unknown>>(node)) {
    return null;
  }
  if (predicate(node)) {
    return node;
  }
  return findElement(node.props.children as ReactNode, predicate);
}

describe('SearchModal', () => {
  beforeEach(() => {
    vi.resetModules();
  });

  afterEach(() => {
    vi.doUnmock('react');
    vi.restoreAllMocks();
  });

  it('renders nothing when closed', () => {
    const html = renderToStaticMarkup(
      <SearchModal open={false} onClose={vi.fn()} onSelect={vi.fn()} />,
    );
    expect(html).toBe('');
  });

  it('renders dialog shell when open', () => {
    const html = renderToStaticMarkup(
      <SearchModal
        open
        onClose={vi.fn()}
        onSelect={vi.fn()}
        searchFn={vi.fn().mockResolvedValue(sampleResults)}
      />,
    );
    expect(html).toContain('role="dialog"');
    expect(html).toContain('role="combobox"');
    expect(html).toContain('aria-controls="arch-search-listbox"');
    expect(html).toContain('aria-live="polite"');
    expect(html).toContain('Search all nodes (including collapsed)…');
  });

  it('calls onSelect and onClose when a result is clicked', async () => {
    const stateValues: unknown[] = ['', sampleResults, false, null, 0];
    let cursor = 0;

    vi.doMock('react', async () => {
      const actual = await vi.importActual<typeof import('react')>('react');
      return {
        ...actual,
        useState: <T,>(initial: T) => {
          const idx = cursor++;
          if (!(idx in stateValues)) {
            stateValues[idx] = initial;
          }
          return [stateValues[idx] as T, (next: T) => { stateValues[idx] = next; }] as const;
        },
        useRef: <T,>(initial: T) => ({ current: initial }),
        useEffect: () => {},
      };
    });

    const { SearchModal: HookedModal } = await import('./SearchModal');
    const onSelect = vi.fn();
    const onClose = vi.fn();
    cursor = 0;
    const tree = HookedModal({
      open: true,
      onClose,
      onSelect,
      searchFn: vi.fn().mockResolvedValue(sampleResults),
    });

    const resultOption = findElement(
      tree,
      (el) =>
        el.type === 'li' &&
        el.props.role === 'option' &&
        String(el.props.className ?? '').includes('arch-search-item'),
    );
    expect(resultOption).not.toBeNull();
    const nestedButton = findElement(resultOption!.props.children as ReactNode, (el) => el.type === 'button');
    expect(nestedButton).toBeNull();
    (resultOption!.props.onClick as () => void)();
    expect(onSelect).toHaveBeenCalledWith(sampleResults[0]);
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
