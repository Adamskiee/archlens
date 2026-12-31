import { describe, expect, it } from 'vitest';
import {
  formatShortcut,
  matchesShortcut,
  SHORTCUTS,
  type ShortcutDefinition,
} from './shortcuts';

function createKeyEvent(
  init: Partial<{
    key: string;
    metaKey: boolean;
    ctrlKey: boolean;
    shiftKey: boolean;
    altKey: boolean;
  }>,
): KeyboardEvent {
  return {
    key: init.key ?? '',
    metaKey: init.metaKey ?? false,
    ctrlKey: init.ctrlKey ?? false,
    shiftKey: init.shiftKey ?? false,
    altKey: init.altKey ?? false,
  } as KeyboardEvent;
}

describe('SHORTCUTS', () => {
  it('defines unique command IDs for all shortcuts', () => {
    const entries = Object.values(SHORTCUTS);
    const ids = entries.map((entry) => entry.id);
    expect(ids.length).toBeGreaterThanOrEqual(15);
    expect(new Set(ids).size).toBe(ids.length);
  });

  it('includes core VS Code shell and existing navigation shortcuts', () => {
    expect(SHORTCUTS.commandPalette.key).toBe('p');
    expect(SHORTCUTS.commandPalette.mod).toBe(true);
    expect(SHORTCUTS.commandPalette.shift).toBe(true);

    expect(SHORTCUTS.toggleSidebar.key).toBe('b');
    expect(SHORTCUTS.toggleSidebar.mod).toBe(true);

    expect(SHORTCUTS.togglePanel.key).toBe('j');
    expect(SHORTCUTS.togglePanel.mod).toBe(true);

    expect(SHORTCUTS.viewExplorer.key).toBe('e');
    expect(SHORTCUTS.viewDiff.key).toBe('g');
    expect(SHORTCUTS.viewDiagnostics.key).toBe('m');
    expect(SHORTCUTS.search.key).toBe('k');
    expect(SHORTCUTS.openProject.key).toBe('o');
    expect(SHORTCUTS.rescan.key).toBe('r');
    expect(SHORTCUTS.fitView.key).toBe('f');
    expect(SHORTCUTS.toggleDiff.key).toBe('F9');
    expect(SHORTCUTS.navBack.key).toBe('ArrowLeft');
    expect(SHORTCUTS.navForward.key).toBe('ArrowRight');
    expect(SHORTCUTS.togglePin.key).toBe('p');
    expect(SHORTCUTS.findPath.key).toBe('f');
  });
});

describe('formatShortcut', () => {
  it('formats Cmd+Shift+P on macOS and Ctrl+Shift+P on Linux/Windows', () => {
    expect(formatShortcut(SHORTCUTS.commandPalette, true)).toBe('⌘⇧P');
    expect(formatShortcut(SHORTCUTS.commandPalette, false)).toBe('Ctrl+Shift+P');
  });

  it('formats Alt and arrow key combinations clearly per platform', () => {
    expect(formatShortcut(SHORTCUTS.navBack, true)).toBe('⌥←');
    expect(formatShortcut(SHORTCUTS.navBack, false)).toBe('Alt+Left');
    expect(formatShortcut(SHORTCUTS.navForward, true)).toBe('⌥→');
    expect(formatShortcut(SHORTCUTS.navForward, false)).toBe('Alt+Right');
    expect(formatShortcut(SHORTCUTS.togglePin, true)).toBe('⌥P');
    expect(formatShortcut(SHORTCUTS.togglePin, false)).toBe('Alt+P');
  });

  it('formats function keys without modifier prefixes', () => {
    expect(formatShortcut(SHORTCUTS.toggleDiff, true)).toBe('F9');
    expect(formatShortcut(SHORTCUTS.toggleDiff, false)).toBe('F9');
  });
});

describe('matchesShortcut', () => {
  it('matches primary modifier using metaKey or ctrlKey', () => {
    expect(
      matchesShortcut(
        createKeyEvent({ key: 'P', metaKey: true, shiftKey: true }),
        SHORTCUTS.commandPalette,
      ),
    ).toBe(true);
    expect(
      matchesShortcut(
        createKeyEvent({ key: 'p', ctrlKey: true, shiftKey: true }),
        SHORTCUTS.commandPalette,
      ),
    ).toBe(true);
  });

  it('rejects missing or extra modifiers', () => {
    expect(
      matchesShortcut(
        createKeyEvent({ key: 'p', ctrlKey: true, shiftKey: false }),
        SHORTCUTS.commandPalette,
      ),
    ).toBe(false);
    expect(
      matchesShortcut(
        createKeyEvent({ key: 'b', ctrlKey: true, shiftKey: true }),
        SHORTCUTS.toggleSidebar,
      ),
    ).toBe(false);
    expect(
      matchesShortcut(
        createKeyEvent({ key: 'p', altKey: true, ctrlKey: true }),
        SHORTCUTS.togglePin,
      ),
    ).toBe(false);
  });

  it('matches exact key names case-insensitively for letters and F-keys', () => {
    expect(matchesShortcut(createKeyEvent({ key: 'F9' }), SHORTCUTS.toggleDiff)).toBe(true);
    expect(matchesShortcut(createKeyEvent({ key: 'f9' }), SHORTCUTS.toggleDiff)).toBe(true);
    expect(
      matchesShortcut(
        createKeyEvent({ key: 'ArrowLeft', altKey: true }),
        SHORTCUTS.navBack,
      ),
    ).toBe(true);

    const custom: ShortcutDefinition = {
      id: 'test.custom',
      label: 'Custom',
      category: 'Test',
      key: 'Escape',
    };
    expect(matchesShortcut(createKeyEvent({ key: 'Escape' }), custom)).toBe(true);
    expect(matchesShortcut(createKeyEvent({ key: 'Enter' }), custom)).toBe(false);
  });
});
