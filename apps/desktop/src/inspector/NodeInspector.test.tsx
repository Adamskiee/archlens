import { isValidElement, type ReactElement, type ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { NodeInspector } from './NodeInspector';
import type { NodeDetails } from '../api/tauri';

const sampleDetails: NodeDetails = {
  node: {
    id: 'action:CreateOrder',
    label: 'CreateOrder',
    layer: 'action',
    domain: 'Orders',
    file: 'app/Actions/CreateOrder.php',
    line: 14,
    signals: {
      has_lifecycle_hook: false,
      uses_transaction: true,
      uses_row_lock: true,
      uses_after_commit: false,
      extensions: {
        laravel: {
          route_key: 'uuid',
        },
      },
    },
  },
  parent_cluster_id: 'domain:orders',
  abs_file: '/repo/app/Actions/CreateOrder.php',
  incoming: [
    {
      from: 'route:POST /orders',
      to: 'action:CreateOrder',
      other_id: 'route:POST /orders',
      other_label: 'POST /orders',
      other_layer: 'route',
      other_cluster_id: 'layer:route',
      kind: 'route_action',
      confidence: 'detected',
      label: null,
      from_method: null,
      file: 'routes/web.php',
      line: 10,
    },
  ],
  outgoing: [
    {
      from: 'action:CreateOrder',
      to: 'model:Order',
      other_id: 'model:Order',
      other_label: 'Order',
      other_layer: 'model',
      other_cluster_id: 'domain:orders',
      kind: 'writes',
      confidence: 'inferred',
      label: null,
      from_method: 'handle',
      file: 'app/Actions/CreateOrder.php',
      line: 22,
    },
  ],
};

describe('NodeInspector', () => {
  it('renders streamlined header, auto-expanded runtime signals, collapsed edges, and actions', () => {
    const html = renderToStaticMarkup(
      <NodeInspector
        details={sampleDetails}
        loading={false}
        error={null}
        diffStatus="modified"
        onClose={vi.fn()}
        onSelectNeighbor={vi.fn()}
        onCopyContext={vi.fn().mockResolvedValue(undefined)}
      />,
    );

    expect(html).not.toContain('id="arch-editor-select"');
    expect(html).not.toContain('arch-inspector-badges');
    expect(html).toContain('arch-inspector-meta-line');
    expect(html).toContain('CreateOrder');
    expect(html).toContain('action · Orders · modified');
    expect(html).toContain('app/Actions/CreateOrder.php:14');
    expect(html).toContain('Copy Context Packet');
    expect(html).toContain('Open in IDE');
    expect(html).toContain('Copy Open Command');
    expect(html).toContain('Source Peek');
    expect(html).toMatch(/Runtime Signals[\s\S]*?aria-expanded="true"|aria-expanded="true"[\s\S]*?Runtime Signals/);
    expect(html).toContain('transaction');
    expect(html).toContain('row lock');
    expect(html).toContain('laravel.route_key=&quot;uuid&quot;');
    expect(html).toContain('arch-pill--signal-ext-laravel-route_key');
    expect(html).toMatch(/aria-expanded="false"[^>]*>[\s\S]*?Incoming Edges \(1\)/);
    expect(html).toMatch(/aria-expanded="false"[^>]*>[\s\S]*?Outgoing Edges \(1\)/);
    expect(html).not.toContain('POST /orders');
    expect(html).not.toContain('method: handle');
  });

  it('hides Runtime Signals section completely when no signals are present', () => {
    const detailsNoSignals: NodeDetails = {
      ...sampleDetails,
      node: {
        ...sampleDetails.node,
        signals: {
          has_lifecycle_hook: false,
          uses_transaction: false,
          uses_row_lock: false,
          uses_after_commit: false,
          extensions: {},
        },
      },
    };

    const html = renderToStaticMarkup(
      <NodeInspector
        details={detailsNoSignals}
        loading={false}
        error={null}
        diffStatus={null}
        onClose={vi.fn()}
        onSelectNeighbor={vi.fn()}
        onCopyContext={vi.fn().mockResolvedValue(undefined)}
      />,
    );

    expect(html).not.toContain('Runtime Signals');
    expect(html).not.toContain('None detected');
    expect(html).toContain('action · Orders');
  });

  it('renders loading and error states cleanly', () => {
    const html = renderToStaticMarkup(
      <NodeInspector
        details={null}
        loading
        error="Node lookup failed"
        diffStatus={null}
        onClose={vi.fn()}
        onSelectNeighbor={vi.fn()}
        onCopyContext={vi.fn().mockResolvedValue(undefined)}
      />,
    );

    expect(html).toContain('Loading node details…');
    expect(html).toContain('aria-live="polite"');
    expect(html).toContain('Node lookup failed');
  });

  it('renders Impact Mode button and depth selector when onTriggerImpact is provided', () => {
    const html = renderToStaticMarkup(
      <NodeInspector
        details={sampleDetails}
        loading={false}
        error={null}
        diffStatus={null}
        impactActive={false}
        impactDepth={4}
        onImpactDepthChange={vi.fn()}
        onTriggerImpact={vi.fn()}
        onClearImpact={vi.fn()}
        onClose={vi.fn()}
        onSelectNeighbor={vi.fn()}
        onCopyContext={vi.fn().mockResolvedValue(undefined)}
      />,
    );

    expect(html).toContain('Impact Mode');
    expect(html).toContain('Impact traversal depth');
    expect(html).toContain('4 hops');
  });

  it('labels peek toggle as Source / Diff Peek when diff overlay is active for changed node', () => {
    const html = renderToStaticMarkup(
      <NodeInspector
        details={sampleDetails}
        loading={false}
        error={null}
        diffStatus="modified"
        diffActive
        diffBaseRef="main"
        onClose={vi.fn()}
        onSelectNeighbor={vi.fn()}
        onCopyContext={vi.fn().mockResolvedValue(undefined)}
      />,
    );

    expect(html).toContain('Source / Diff Peek');
    expect(html).toContain('aria-expanded="false"');
  });

  describe('feedback reset on node switch', () => {
    const secondDetails: NodeDetails = {
      ...sampleDetails,
      node: {
        ...sampleDetails.node,
        id: 'model:Order',
        label: 'Order',
        layer: 'model',
        file: 'app/Models/Order.php',
        line: 5,
      },
      abs_file: '/repo/app/Models/Order.php',
    };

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

    beforeEach(() => {
      vi.resetModules();
    });

    afterEach(() => {
      vi.useRealTimers();
      vi.doUnmock('react');
      vi.restoreAllMocks();
    });

    it('resets copy feedback and action error when details.node.id changes', async () => {
      const stateValues: unknown[] = [];
      const refValues: Array<{ current: unknown }> = [];
      let stateCursor = 0;
      let refCursor = 0;
      let prevDeps: unknown[] | undefined;
      let pendingEffects: Array<() => void> = [];

      vi.doMock('react', async () => {
        const actual = await vi.importActual<typeof import('react')>('react');
        return {
          ...actual,
          useRef: <T,>(initial: T) => {
            const index = refCursor++;
            if (!(index in refValues)) {
              refValues[index] = { current: initial };
            }
            return refValues[index] as { current: T };
          },
          useState: <T,>(initial: T) => {
            const index = stateCursor++;
            if (!(index in stateValues)) {
              stateValues[index] = initial;
            }
            const setState = (next: T) => {
              stateValues[index] = next;
            };
            return [stateValues[index] as T, setState] as const;
          },
          useEffect: (fn: () => void, deps?: unknown[]) => {
            if (!deps) {
              return;
            }
            if (deps.length === 0) {
              return;
            }
            const changed =
              !prevDeps ||
              deps.length !== prevDeps.length ||
              deps.some((dep, i) => !Object.is(dep, prevDeps![i]));
            prevDeps = deps;
            if (changed) {
              pendingEffects.push(fn);
            }
          },
        };
      });

      const { NodeInspector: HookedInspector } = await import('./NodeInspector');

      const render = (details: NodeDetails, onCopyContext: (id: string) => Promise<void>) => {
        let dirty = true;
        let tree: ReactNode = null;
        while (dirty) {
          dirty = false;
          stateCursor = 0;
          refCursor = 0;
          pendingEffects = [];
          tree = HookedInspector({
            details,
            loading: false,
            error: null,
            diffStatus: null,
            onClose: vi.fn(),
            onSelectNeighbor: vi.fn(),
            onCopyContext,
          });
          if (pendingEffects.length > 0) {
            for (const effect of pendingEffects) {
              effect();
            }
            dirty = true;
          }
        }
        return tree;
      };

      const copySuccess = vi.fn().mockResolvedValue(undefined);
      let tree = render(sampleDetails, copySuccess);

      // Trigger successful copy -> feedback is set.
      const copyBtn = findElement(
        tree,
        (el) => el.type === 'button' && el.props.children === 'Copy Context Packet',
      );
      expect(copyBtn).not.toBeNull();
      (copyBtn!.props.onClick as () => void)();
      await Promise.resolve();
      await Promise.resolve();

      // Re-render with the SAME node id -> feedback persists.
      tree = render(sampleDetails, copySuccess);
      expect(findElement(tree, (el) => el.props.className === 'arch-inspector-feedback')).not.toBeNull();

      // Switch to a DIFFERENT node id -> feedback resets.
      tree = render(secondDetails, copySuccess);
      expect(findElement(tree, (el) => el.props.className === 'arch-inspector-feedback')).toBeNull();

      // Trigger failing copy -> actionError is set.
      const copyFail = vi.fn().mockRejectedValue(new Error('Clipboard denied'));
      tree = render(secondDetails, copyFail);
      const failBtn = findElement(
        tree,
        (el) => el.type === 'button' && el.props.children === 'Copy Context Packet',
      );
      (failBtn!.props.onClick as () => void)();
      await Promise.resolve();
      await Promise.resolve();

      // Re-render with the SAME node id -> actionError persists.
      tree = render(secondDetails, copyFail);
      expect(findElement(tree, (el) => el.props.className === 'arch-inspector-error')).not.toBeNull();

      // Switch back to the FIRST node id -> actionError resets.
      tree = render(sampleDetails, copyFail);
      expect(findElement(tree, (el) => el.props.className === 'arch-inspector-error')).toBeNull();
    });

    it('uses @tauri-apps/plugin-clipboard-manager writeText when copying open command', async () => {
      const writeTextMock = vi.fn().mockResolvedValue(undefined);
      vi.doMock('@tauri-apps/plugin-clipboard-manager', () => ({
        writeText: writeTextMock,
      }));

      const stateValues: unknown[] = [];
      const refValues: Array<{ current: unknown }> = [];
      let stateCursor = 0;
      let refCursor = 0;

      vi.doMock('react', async () => {
        const actual = await vi.importActual<typeof import('react')>('react');
        return {
          ...actual,
          useRef: <T,>(initial: T) => {
            const index = refCursor++;
            if (!(index in refValues)) {
              refValues[index] = { current: initial };
            }
            return refValues[index] as { current: T };
          },
          useState: <T,>(initial: T) => {
            const index = stateCursor++;
            if (!(index in stateValues)) {
              stateValues[index] = initial;
            }
            const setState = (next: T) => {
              stateValues[index] = next;
            };
            return [stateValues[index] as T, setState] as const;
          },
          useEffect: () => {},
        };
      });

      const { NodeInspector: HookedInspector } = await import('./NodeInspector');
      const tree = HookedInspector({
        details: sampleDetails,
        loading: false,
        error: null,
        diffStatus: null,
        onClose: vi.fn(),
        onSelectNeighbor: vi.fn(),
        onCopyContext: vi.fn().mockResolvedValue(undefined),
      });

      const openBtn = findElement(
        tree,
        (el) => el.type === 'button' && el.props.children === 'Copy Open Command',
      );
      expect(openBtn).not.toBeNull();
      (openBtn!.props.onClick as () => void)();
      await Promise.resolve();

      expect(writeTextMock).toHaveBeenCalledTimes(1);
      expect(writeTextMock).toHaveBeenCalledWith(expect.stringContaining('CreateOrder.php:14'));
    });

    it('auto-dismisses copy feedback after 3000ms', async () => {
      vi.useFakeTimers();

      const stateValues: unknown[] = [];
      const refValues: Array<{ current: unknown }> = [];
      let stateCursor = 0;
      let refCursor = 0;

      vi.doMock('react', async () => {
        const actual = await vi.importActual<typeof import('react')>('react');
        return {
          ...actual,
          useRef: <T,>(initial: T) => {
            const index = refCursor++;
            if (!(index in refValues)) {
              refValues[index] = { current: initial };
            }
            return refValues[index] as { current: T };
          },
          useState: <T,>(initial: T) => {
            const index = stateCursor++;
            if (!(index in stateValues)) {
              stateValues[index] = initial;
            }
            const setState = (next: T) => {
              stateValues[index] = next;
            };
            return [stateValues[index] as T, setState] as const;
          },
          useEffect: () => {},
        };
      });

      const { NodeInspector: HookedInspector } = await import('./NodeInspector');
      const copySuccess = vi.fn().mockResolvedValue(undefined);
      const render = () => {
        stateCursor = 0;
        refCursor = 0;
        return HookedInspector({
          details: sampleDetails,
          loading: false,
          error: null,
          diffStatus: null,
          onClose: vi.fn(),
          onSelectNeighbor: vi.fn(),
          onCopyContext: copySuccess,
        });
      };

      let tree = render();
      const copyBtn = findElement(
        tree,
        (el) => el.type === 'button' && el.props.children === 'Copy Context Packet',
      );
      expect(copyBtn).not.toBeNull();
      (copyBtn!.props.onClick as () => void)();
      await Promise.resolve();
      await Promise.resolve();

      tree = render();
      expect(findElement(tree, (el) => el.props.className === 'arch-inspector-feedback')).not.toBeNull();

      vi.advanceTimersByTime(2999);
      tree = render();
      expect(findElement(tree, (el) => el.props.className === 'arch-inspector-feedback')).not.toBeNull();

      vi.advanceTimersByTime(1);
      tree = render();
      expect(findElement(tree, (el) => el.props.className === 'arch-inspector-feedback')).toBeNull();
    });

    it('invokes openInIde with rel path, line, and editorCommand when clicking Open in IDE', async () => {
      const openInIdeMock = vi.fn().mockResolvedValue(undefined);
      vi.doMock('../api/tauri', async () => {
        const actual = await vi.importActual<typeof import('../api/tauri')>('../api/tauri');
        return {
          ...actual,
          openInIde: openInIdeMock,
        };
      });

      const stateValues: unknown[] = [];
      const refValues: Array<{ current: unknown }> = [];
      let stateCursor = 0;
      let refCursor = 0;

      vi.doMock('react', async () => {
        const actual = await vi.importActual<typeof import('react')>('react');
        return {
          ...actual,
          useRef: <T,>(initial: T) => {
            const index = refCursor++;
            if (!(index in refValues)) {
              refValues[index] = { current: initial };
            }
            return refValues[index] as { current: T };
          },
          useState: <T,>(initial: T) => {
            const index = stateCursor++;
            if (!(index in stateValues)) {
              stateValues[index] = initial;
            }
            const setState = (next: T) => {
              stateValues[index] = next;
            };
            return [stateValues[index] as T, setState] as const;
          },
          useEffect: () => {},
        };
      });

      const { NodeInspector: HookedInspector } = await import('./NodeInspector');
      const tree = HookedInspector({
        details: sampleDetails,
        loading: false,
        error: null,
        diffStatus: null,
        editorCommand: 'cursor',
        onClose: vi.fn(),
        onSelectNeighbor: vi.fn(),
        onCopyContext: vi.fn().mockResolvedValue(undefined),
      });

      const openBtn = findElement(
        tree,
        (el) => el.type === 'button' && el.props.children === 'Open in IDE',
      );
      expect(openBtn).not.toBeNull();
      (openBtn!.props.onClick as () => void)();
      await Promise.resolve();

      expect(openInIdeMock).toHaveBeenCalledTimes(1);
      expect(openInIdeMock).toHaveBeenCalledWith('app/Actions/CreateOrder.php', 14, 'cursor');
    });

    it('toggles Source / Diff Peek drawer and loads source snippet and diff hunk', async () => {
      const getSourceSnippetMock = vi.fn().mockResolvedValue({
        rel_path: 'app/Actions/CreateOrder.php',
        start_line: 13,
        end_line: 15,
        total_lines: 40,
        focus_line: 14,
        truncated: true,
        lines: [
          { line_number: 13, content: 'class CreateOrder {' },
          { line_number: 14, content: '    public function handle() {}' },
          { line_number: 15, content: '}' },
        ],
      });
      const getGitDiffHunkMock = vi.fn().mockResolvedValue({
        rel_path: 'app/Actions/CreateOrder.php',
        base_ref: 'main',
        diff: '@@ -12,2 +12,2 @@\n-old\n+new',
        line_count: 3,
        truncated: false,
      });

      vi.doMock('../api/tauri', async () => {
        const actual = await vi.importActual<typeof import('../api/tauri')>('../api/tauri');
        return {
          ...actual,
          getSourceSnippet: getSourceSnippetMock,
          getGitDiffHunk: getGitDiffHunkMock,
        };
      });

      const stateValues: unknown[] = [];
      const refValues: Array<{ current: unknown }> = [];
      let stateCursor = 0;
      let refCursor = 0;

      vi.doMock('react', async () => {
        const actual = await vi.importActual<typeof import('react')>('react');
        return {
          ...actual,
          useRef: <T,>(initial: T) => {
            const index = refCursor++;
            if (!(index in refValues)) {
              refValues[index] = { current: initial };
            }
            return refValues[index] as { current: T };
          },
          useState: <T,>(initial: T) => {
            const index = stateCursor++;
            if (!(index in stateValues)) {
              stateValues[index] = initial;
            }
            const setState = (next: T) => {
              stateValues[index] = next;
            };
            return [stateValues[index] as T, setState] as const;
          },
          useEffect: () => {},
        };
      });

      const { NodeInspector: HookedInspector } = await import('./NodeInspector');
      const render = (diffActive: boolean) => {
        stateCursor = 0;
        refCursor = 0;
        return HookedInspector({
          details: sampleDetails,
          loading: false,
          error: null,
          diffStatus: diffActive ? 'modified' : null,
          diffActive,
          diffBaseRef: 'main',
          onClose: vi.fn(),
          onSelectNeighbor: vi.fn(),
          onCopyContext: vi.fn().mockResolvedValue(undefined),
        });
      };

      // Initially collapsed.
      let tree = render(true);
      expect(findElement(tree, (el) => el.props.id === 'arch-peek-drawer')).toBeNull();

      // Open drawer -> loads source snippet by default before switch effect runs.
      const toggleBtn = findElement(
        tree,
        (el) => el.type === 'button' && el.props['aria-controls'] === 'arch-peek-drawer',
      );
      expect(toggleBtn).not.toBeNull();
      (toggleBtn!.props.onClick as () => void)();
      await Promise.resolve();
      await Promise.resolve();

      tree = render(true);
      expect(findElement(tree, (el) => el.props.id === 'arch-peek-drawer')).not.toBeNull();
      expect(getSourceSnippetMock).toHaveBeenCalledWith('app/Actions/CreateOrder.php', 14);
      expect(findElement(tree, (el) => el.props.className === 'arch-peek-line arch-peek-line--focus')).not.toBeNull();

      // Switch to Diff Hunk tab -> loads diff hunk.
      const diffTab = findElement(
        tree,
        (el) => el.type === 'button' && el.props.role === 'tab' && el.props.children === 'Diff Hunk',
      );
      expect(diffTab).not.toBeNull();
      (diffTab!.props.onClick as () => void)();
      await Promise.resolve();
      await Promise.resolve();

      tree = render(true);
      expect(getGitDiffHunkMock).toHaveBeenCalledWith('app/Actions/CreateOrder.php', 'main');
      expect(findElement(tree, (el) => el.props.className === 'arch-peek-diff-line arch-peek-diff-add')).not.toBeNull();
      expect(findElement(tree, (el) => el.props.className === 'arch-peek-diff-line arch-peek-diff-del')).not.toBeNull();
    });

    it('renders searchable Symbol Outline with visibility, signatures, line numbers, and filters', async () => {
      const detailsWithSymbols: NodeDetails = {
        ...sampleDetails,
        node: {
          ...sampleDetails.node,
          symbols: [
            { name: 'CreateOrder', kind: 'class', visibility: 'public', line: 8 },
            {
              name: 'handle',
              kind: 'method',
              visibility: 'public',
              signature: 'handle(OrderData $data): Order',
              line: 14,
            },
            {
              name: 'guardStock',
              kind: 'method',
              visibility: 'private',
              signature: 'guardStock(int $qty): void',
              line: 42,
            },
          ],
        },
      };

      const html = renderToStaticMarkup(
        <NodeInspector
          details={detailsWithSymbols}
          loading={false}
          error={null}
          diffStatus={null}
          activeMethodName="handle"
          onSelectMethod={vi.fn()}
          onClose={vi.fn()}
          onSelectNeighbor={vi.fn()}
          onCopyContext={vi.fn().mockResolvedValue(undefined)}
        />,
      );

      expect(html).toMatch(/aria-expanded="false"[^>]*>[\s\S]*?Symbol Outline \(3\)/);
      expect(html).not.toContain('aria-label="Filter symbols"');

      // Test interactive filtering and method highlight callback via mocked hooks.
      const stateValues: unknown[] = [];
      const refValues: Array<{ current: unknown }> = [];
      let stateCursor = 0;
      let refCursor = 0;
      const onSelectMethod = vi.fn();

      vi.doMock('react', async () => {
        const actual = await vi.importActual<typeof import('react')>('react');
        return {
          ...actual,
          useRef: <T,>(initial: T) => {
            const index = refCursor++;
            if (!(index in refValues)) {
              refValues[index] = { current: initial };
            }
            return refValues[index] as { current: T };
          },
          useState: <T,>(initial: T) => {
            const index = stateCursor++;
            if (!(index in stateValues)) {
              stateValues[index] = initial;
            }
            const setState = (next: T) => {
              stateValues[index] = next;
            };
            return [stateValues[index] as T, setState] as const;
          },
          useEffect: () => {},
        };
      });

      const { NodeInspector: HookedInspector } = await import('./NodeInspector');
      const render = () => {
        stateCursor = 0;
        refCursor = 0;
        return HookedInspector({
          details: detailsWithSymbols,
          loading: false,
          error: null,
          diffStatus: null,
          activeMethodName: 'handle',
          onSelectMethod,
          onClose: vi.fn(),
          onSelectNeighbor: vi.fn(),
          onCopyContext: vi.fn().mockResolvedValue(undefined),
        });
      };

      let tree = render();
      const searchInput = findElement(
        tree,
        (el) => el.type === 'input' && el.props['aria-label'] === 'Filter symbols',
      );
      expect(searchInput).not.toBeNull();
      (searchInput!.props.onChange as (e: { target: { value: string } }) => void)({
        target: { value: 'guard' },
      });

      tree = render();
      const guardBtn = findElement(
        tree,
        (el) => el.type === 'button' && el.props.children === 'guardStock',
      );
      expect(guardBtn).not.toBeNull();
      expect(
        findElement(tree, (el) => el.type === 'button' && el.props.children === 'handle'),
      ).toBeNull();

      (guardBtn!.props.onClick as () => void)();
      expect(onSelectMethod).toHaveBeenCalledWith('action:CreateOrder', 'guardStock');
    });

    it('invokes onTraceFlow with node id, label, and depth when Trace Downstream Flow is clicked', async () => {
      const onTraceFlow = vi.fn();
      const stateValues: unknown[] = [];
      const refValues: Array<{ current: unknown }> = [];
      let stateCursor = 0;
      let refCursor = 0;

      vi.doMock('react', async () => {
        const actual = await vi.importActual<typeof import('react')>('react');
        return {
          ...actual,
          useRef: <T,>(initial: T) => {
            const index = refCursor++;
            if (!(index in refValues)) {
              refValues[index] = { current: initial };
            }
            return refValues[index] as { current: T };
          },
          useState: <T,>(initial: T) => {
            const index = stateCursor++;
            if (!(index in stateValues)) {
              stateValues[index] = initial;
            }
            const setState = (next: T) => {
              stateValues[index] = next;
            };
            return [stateValues[index] as T, setState] as const;
          },
          useEffect: () => {},
        };
      });

      const { NodeInspector: HookedInspector } = await import('./NodeInspector');
      const tree = HookedInspector({
        details: sampleDetails,
        loading: false,
        error: null,
        diffStatus: null,
        impactDepth: 4,
        onTraceFlow,
        onClose: vi.fn(),
        onSelectNeighbor: vi.fn(),
        onCopyContext: vi.fn().mockResolvedValue(undefined),
      });

      const traceBtn = findElement(
        tree,
        (el) => el.type === 'button' && el.props.children === 'Trace Downstream Flow',
      );
      expect(traceBtn).not.toBeNull();
      (traceBtn!.props.onClick as () => void)();
      expect(onTraceFlow).toHaveBeenCalledWith('action:CreateOrder', 'CreateOrder', 4);
    });
  });
});
