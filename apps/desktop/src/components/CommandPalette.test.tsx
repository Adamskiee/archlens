import { isValidElement, type ReactElement, type ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { CommandPalette, type CommandPaletteItem } from './CommandPalette';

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

function findAllElements(
  node: ReactNode,
  predicate: (el: ReactElement<Record<string, unknown>>) => boolean,
  acc: ReactElement<Record<string, unknown>>[] = [],
): ReactElement<Record<string, unknown>>[] {
  if (Array.isArray(node)) {
    for (const item of node) {
      findAllElements(item, predicate, acc);
    }
    return acc;
  }
  if (!isValidElement<Record<string, unknown>>(node)) {
    return acc;
  }
  if (predicate(node)) {
    acc.push(node);
  }
  return findAllElements(node.props.children as ReactNode, predicate, acc);
}

const sampleCommands: CommandPaletteItem[] = [
  {
    id: 'sidebar.toggle',
    label: 'Toggle Sidebar',
    category: 'View',
    shortcut: 'Ctrl+B',
    onSelect: vi.fn(),
  },
  {
    id: 'diff.toggle',
    label: 'Toggle Diff Overlay',
    category: 'Diff',
    shortcut: 'F9',
    onSelect: vi.fn(),
  },
  {
    id: 'graph.findPath',
    label: 'Find Path Between Selected Nodes',
    category: 'Analysis',
    shortcut: 'Ctrl+Shift+F',
    disabled: true,
    disabledReason: 'Select two nodes first',
    onSelect: vi.fn(),
  },
];

describe('CommandPalette', () => {
  beforeEach(() => {
    vi.resetModules();
  });

  afterEach(() => {
    vi.doUnmock('react');
    vi.restoreAllMocks();
  });

  it('renders nothing when closed', () => {
    const html = renderToStaticMarkup(
      <CommandPalette open={false} commands={sampleCommands} onClose={vi.fn()} />,
    );
    expect(html).toBe('');
  });

  it('renders dialog, search input, categories, shortcut hints, and disabled reason when open', () => {
    const html = renderToStaticMarkup(
      <CommandPalette open commands={sampleCommands} onClose={vi.fn()} />,
    );
    expect(html).toContain('role="dialog"');
    expect(html).toContain('role="listbox"');
    expect(html).toContain('Type a command');
    expect(html).toContain('Toggle Sidebar');
    expect(html).toContain('Ctrl+B');
    expect(html).toContain('View');
    expect(html).toContain('Diff');
    expect(html).toContain('Select two nodes first');
    expect(html).toContain('aria-disabled="true"');
  });

  it('filters commands by substring across label and category', async () => {
    const stateValues: unknown[] = ['diff', 0];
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
        useMemo: <T,>(factory: () => T) => factory(),
      };
    });

    const { CommandPalette: HookedPalette } = await import('./CommandPalette');
    cursor = 0;
    const tree = HookedPalette({
      open: true,
      commands: sampleCommands,
      onClose: vi.fn(),
    });
    const options = findAllElements(tree, (el) => el.props.role === 'option');
    expect(options).toHaveLength(1);
    expect(options[0].key).toBe('diff.toggle');
  });

  it('executes enabled command on Enter and closes, ignores disabled command', async () => {
    const enabledSelect = vi.fn();
    const disabledSelect = vi.fn();
    const onClose = vi.fn();
    const commands: CommandPaletteItem[] = [
      {
        id: 'cmd.enabled',
        label: 'Run Enabled',
        category: 'View',
        onSelect: enabledSelect,
      },
      {
        id: 'cmd.disabled',
        label: 'Run Disabled',
        category: 'View',
        disabled: true,
        disabledReason: 'Open a project first',
        onSelect: disabledSelect,
      },
    ];

    const stateValues: unknown[] = ['', 0];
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
        useMemo: <T,>(factory: () => T) => factory(),
      };
    });

    const { CommandPalette: HookedPalette } = await import('./CommandPalette');

    cursor = 0;
    const tree = HookedPalette({ open: true, commands, onClose });
    const input = findElement(tree, (el) => el.type === 'input');
    expect(input).not.toBeNull();

    const preventDefault = vi.fn();
    (input!.props.onKeyDown as (event: unknown) => void)({
      key: 'Enter',
      preventDefault,
    });
    expect(enabledSelect).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);

    // Move active index to disabled item and verify it does not fire
    onClose.mockClear();
    stateValues[1] = 1;
    cursor = 0;
    const tree2 = HookedPalette({ open: true, commands, onClose });
    const input2 = findElement(tree2, (el) => el.type === 'input');
    (input2!.props.onKeyDown as (event: unknown) => void)({
      key: 'Enter',
      preventDefault,
    });
    expect(disabledSelect).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();

    // Verify Escape closes
    (input2!.props.onKeyDown as (event: unknown) => void)({
      key: 'Escape',
      preventDefault,
    });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('calls onSelect and onClose on clicking enabled option', async () => {
    const onSelect = vi.fn();
    const onClose = vi.fn();
    const stateValues: unknown[] = ['', 0];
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
        useMemo: <T,>(factory: () => T) => factory(),
      };
    });

    const { CommandPalette: HookedPalette } = await import('./CommandPalette');
    cursor = 0;
    const tree = HookedPalette({
      open: true,
      commands: [
        { id: 'cmd.click', label: 'Clickable', category: 'Shell', onSelect },
      ],
      onClose,
    });
    const option = findElement(tree, (el) => el.props.role === 'option');
    expect(option).not.toBeNull();
    (option!.props.onClick as () => void)();
    expect(onSelect).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
