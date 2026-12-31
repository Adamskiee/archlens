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
    const dialog = findElement(tree, (el) => el.props.role === 'dialog');
    expect(dialog).not.toBeNull();
    const input = findElement(tree, (el) => el.type === 'input');
    expect(input).not.toBeNull();
    expect(input!.props['aria-activedescendant']).toBe('arch-command-option-cmd.enabled');

    const preventDefault = vi.fn();
    const stopPropagation = vi.fn();
    (dialog!.props.onKeyDown as (event: unknown) => void)({
      key: 'Enter',
      preventDefault,
      stopPropagation,
    });
    expect(enabledSelect).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(stopPropagation).toHaveBeenCalled();

    // Move active index to disabled item and verify it does not fire
    onClose.mockClear();
    stateValues[1] = 1;
    cursor = 0;
    const tree2 = HookedPalette({ open: true, commands, onClose });
    const dialog2 = findElement(tree2, (el) => el.props.role === 'dialog');
    (dialog2!.props.onKeyDown as (event: unknown) => void)({
      key: 'Enter',
      preventDefault,
      stopPropagation,
    });
    expect(disabledSelect).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();

    // Verify Escape closes
    (dialog2!.props.onKeyDown as (event: unknown) => void)({
      key: 'Escape',
      preventDefault,
      stopPropagation,
    });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('navigates with ArrowDown/ArrowUp/Home/End and scrolls active option into view', async () => {
    const stateValues: unknown[] = ['', 0];
    const refValues: Array<{ current: unknown }> = [];
    const effects: Array<() => void> = [];
    let stateCursor = 0;
    let refCursor = 0;

    vi.doMock('react', async () => {
      const actual = await vi.importActual<typeof import('react')>('react');
      return {
        ...actual,
        useState: <T,>(initial: T) => {
          const idx = stateCursor++;
          if (!(idx in stateValues)) {
            stateValues[idx] = initial;
          }
          return [
            stateValues[idx] as T,
            (next: T | ((prev: T) => T)) => {
              stateValues[idx] =
                typeof next === 'function'
                  ? (next as (prev: T) => T)(stateValues[idx] as T)
                  : next;
            },
          ] as const;
        },
        useRef: <T,>(initial: T) => {
          const idx = refCursor++;
          if (!refValues[idx]) {
            refValues[idx] = { current: initial };
          }
          return refValues[idx];
        },
        useEffect: (fn: () => void) => {
          effects.push(fn);
        },
        useMemo: <T,>(factory: () => T) => factory(),
      };
    });

    const { CommandPalette: HookedPalette } = await import('./CommandPalette');

    const renderPalette = () => {
      stateCursor = 0;
      refCursor = 0;
      effects.length = 0;
      return HookedPalette({ open: true, commands: sampleCommands, onClose: vi.fn() });
    };

    const tree = renderPalette();
    const dialog = findElement(tree, (el) => el.props.role === 'dialog');
    const options = findAllElements(tree, (el) => el.props.role === 'option');
    const scrollSpies = options.map((opt, idx) => {
      const spy = vi.fn();
      (opt.props.ref as ((el: unknown) => void) | undefined)?.({ scrollIntoView: spy });
      expect(opt.props.id).toBe(`arch-command-option-${sampleCommands[idx].id}`);
      return spy;
    });

    const preventDefault = vi.fn();
    const stopPropagation = vi.fn();
    (dialog!.props.onKeyDown as (event: unknown) => void)({
      key: 'ArrowDown',
      preventDefault,
      stopPropagation,
    });
    expect(stateValues[1]).toBe(1);

    renderPalette();
    // Run the activeIndex scroll effect (the [open] effect only runs when open toggles).
    effects[effects.length - 1]();
    expect(scrollSpies[1]).toHaveBeenCalledWith({ block: 'nearest' });

    (dialog!.props.onKeyDown as (event: unknown) => void)({
      key: 'End',
      preventDefault,
      stopPropagation,
    });
    expect(stateValues[1]).toBe(sampleCommands.length - 1);

    (dialog!.props.onKeyDown as (event: unknown) => void)({
      key: 'Home',
      preventDefault,
      stopPropagation,
    });
    expect(stateValues[1]).toBe(0);

    (dialog!.props.onKeyDown as (event: unknown) => void)({
      key: 'ArrowUp',
      preventDefault,
      stopPropagation,
    });
    expect(stateValues[1]).toBe(sampleCommands.length - 1);
  });

  it('disables pointer hover during keyboard nav and re-enables only on real mouse movement', async () => {
    const stateValues: unknown[] = ['', 0, false];
    const refValues: Array<{ current: unknown }> = [];
    let stateCursor = 0;
    let refCursor = 0;

    vi.doMock('react', async () => {
      const actual = await vi.importActual<typeof import('react')>('react');
      return {
        ...actual,
        useState: <T,>(initial: T) => {
          const idx = stateCursor++;
          if (!(idx in stateValues)) {
            stateValues[idx] = initial;
          }
          return [
            stateValues[idx] as T,
            (next: T | ((prev: T) => T)) => {
              stateValues[idx] =
                typeof next === 'function'
                  ? (next as (prev: T) => T)(stateValues[idx] as T)
                  : next;
            },
          ] as const;
        },
        useRef: <T,>(initial: T) => {
          const idx = refCursor++;
          if (!refValues[idx]) {
            refValues[idx] = { current: initial };
          }
          return refValues[idx];
        },
        useEffect: () => {},
        useMemo: <T,>(factory: () => T) => factory(),
      };
    });

    const { CommandPalette: HookedPalette } = await import('./CommandPalette');
    const renderPalette = () => {
      stateCursor = 0;
      refCursor = 0;
      return HookedPalette({ open: true, commands: sampleCommands, onClose: vi.fn() });
    };

    const tree = renderPalette();
    const dialog = findElement(tree, (el) => el.props.role === 'dialog');
    const preventDefault = vi.fn();
    const stopPropagation = vi.fn();

    // Pressing ArrowDown enables keyboard-nav mode (CSS pointer-events: none on items).
    (dialog!.props.onKeyDown as (event: unknown) => void)({
      key: 'ArrowDown',
      preventDefault,
      stopPropagation,
    });
    expect(stateValues[1]).toBe(1);
    expect(stateValues[2]).toBe(true);

    const treeKb = renderPalette();
    const listbox = findElement(treeKb, (el) => el.props.role === 'listbox');
    expect(String(listbox!.props.className)).toContain('arch-command-list--keyboard-nav');

    const dialogKb = findElement(treeKb, (el) => el.props.role === 'dialog');
    const moveDialog = dialogKb!.props.onMouseMove as (event: { clientX: number; clientY: number }) => void;

    // Initial synthetic hover and <=2px jitter keep keyboard-nav mode active.
    moveDialog({ clientX: 120, clientY: 200 });
    expect(stateValues[2]).toBe(true);
    moveDialog({ clientX: 121, clientY: 201 });
    expect(stateValues[2]).toBe(true);

    // Intentional pointer movement exits keyboard-nav mode.
    moveDialog({ clientX: 150, clientY: 230 });
    expect(stateValues[2]).toBe(false);

    // Now moving over an option updates activeIndex.
    const treeMouse = renderPalette();
    const options = findAllElements(treeMouse, (el) => el.props.role === 'option');
    (options[2].props.onMouseMove as () => void)();
    expect(stateValues[1]).toBe(2);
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
