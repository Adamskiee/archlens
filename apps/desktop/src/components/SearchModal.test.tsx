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
    vi.useRealTimers();
    vi.unstubAllGlobals();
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

  it('invokes searchFn immediately for empty query and debounces non-empty query changes by 150ms', async () => {
    vi.useFakeTimers();
    vi.stubGlobal('HTMLElement', class {});
    vi.stubGlobal('document', { activeElement: null });
    vi.stubGlobal('requestAnimationFrame', () => 1);
    vi.stubGlobal('cancelAnimationFrame', () => {});

    const stateValues: unknown[] = [];
    const refValues: Array<{ current: unknown }> = [];
    const effectRecords: Array<{ deps?: unknown[]; cleanup?: () => void }> = [];
    let stateCursor = 0;
    let refCursor = 0;
    let effectCursor = 0;
    let pendingEffects: Array<{ index: number; fn: () => void | (() => void) }> = [];

    vi.doMock('react', async () => {
      const actual = await vi.importActual<typeof import('react')>('react');
      return {
        ...actual,
        useState: <T,>(initial: T) => {
          const idx = stateCursor++;
          if (!(idx in stateValues)) {
            stateValues[idx] = initial;
          }
          const setState = (next: T | ((prev: T) => T)) => {
            stateValues[idx] =
              typeof next === 'function'
                ? (next as (prev: T) => T)(stateValues[idx] as T)
                : next;
          };
          return [stateValues[idx] as T, setState] as const;
        },
        useRef: <T,>(initial: T) => {
          const idx = refCursor++;
          if (!(idx in refValues)) {
            refValues[idx] = { current: initial };
          }
          return refValues[idx] as { current: T };
        },
        useEffect: (fn: () => void | (() => void), deps?: unknown[]) => {
          const idx = effectCursor++;
          const prev = effectRecords[idx];
          const changed =
            !prev ||
            !deps ||
            !prev.deps ||
            deps.length !== prev.deps.length ||
            deps.some((dep, i) => !Object.is(dep, prev.deps![i]));
          if (changed) {
            effectRecords[idx] = { deps, cleanup: prev?.cleanup };
            pendingEffects.push({ index: idx, fn });
          }
        },
      };
    });

    const { SearchModal: HookedModal } = await import('./SearchModal');
    const searchFn = vi.fn().mockResolvedValue(sampleResults);
    const onClose = vi.fn();
    const onSelect = vi.fn();

    const renderModal = () => {
      let tree: ReactNode = null;
      let ranEffect = true;
      while (ranEffect) {
        ranEffect = false;
        stateCursor = 0;
        refCursor = 0;
        effectCursor = 0;
        pendingEffects = [];
        tree = HookedModal({
          open: true,
          onClose,
          onSelect,
          searchFn,
        });
        if (pendingEffects.length > 0) {
          ranEffect = true;
          for (const effect of pendingEffects) {
            effectRecords[effect.index].cleanup?.();
            const cleanup = effect.fn();
            effectRecords[effect.index].cleanup =
              typeof cleanup === 'function' ? cleanup : undefined;
          }
        }
      }
      return tree;
    };

    let tree = renderModal();

    // Initial open with query === '' invokes searchFn immediately without waiting 150ms.
    expect(searchFn).toHaveBeenCalledTimes(1);
    expect(searchFn).toHaveBeenLastCalledWith('', 50);

    const getInput = (node: ReactNode) =>
      findElement(node, (el) => el.type === 'input' && el.props.role === 'combobox');

    const input1 = getInput(tree);
    expect(input1).not.toBeNull();
    (input1!.props.onChange as (event: { target: { value: string } }) => void)({
      target: { value: 'ord' },
    });
    tree = renderModal();

    vi.advanceTimersByTime(100);
    expect(searchFn).toHaveBeenCalledTimes(1);

    const input2 = getInput(tree);
    expect(input2).not.toBeNull();
    (input2!.props.onChange as (event: { target: { value: string } }) => void)({
      target: { value: 'order' },
    });
    renderModal();

    // Still not called before 150ms elapses after the second change.
    vi.advanceTimersByTime(149);
    expect(searchFn).toHaveBeenCalledTimes(1);

    // Advances to 150ms after second change -> invokes once with latest query ('order').
    vi.advanceTimersByTime(1);
    expect(searchFn).toHaveBeenCalledTimes(2);
    expect(searchFn).toHaveBeenLastCalledWith('order', 50);

    await Promise.resolve();
    await Promise.resolve();
  });
});
