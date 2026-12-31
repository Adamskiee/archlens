import { isMacPlatform } from './platform';

export interface ShortcutDefinition {
  id: string;
  label: string;
  category: string;
  key: string;
  mod?: boolean;
  shift?: boolean;
  alt?: boolean;
}

export const SHORTCUTS = {
  commandPalette: {
    id: 'shell.commandPalette',
    label: 'Command Palette',
    category: 'Shell',
    key: 'p',
    mod: true,
    shift: true,
  },
  toggleSidebar: {
    id: 'shell.toggleSidebar',
    label: 'Toggle Sidebar',
    category: 'View',
    key: 'b',
    mod: true,
  },
  togglePanel: {
    id: 'shell.togglePanel',
    label: 'Toggle Bottom Panel',
    category: 'View',
    key: 'j',
    mod: true,
  },
  viewExplorer: {
    id: 'sidebar.explorer',
    label: 'Show Explorer Sidebar',
    category: 'View',
    key: 'e',
    mod: true,
    shift: true,
  },
  viewDiff: {
    id: 'sidebar.diff',
    label: 'Show Diff Sidebar',
    category: 'Diff',
    key: 'g',
    mod: true,
    shift: true,
  },
  viewDiagnostics: {
    id: 'panel.diagnostics',
    label: 'Show Diagnostics Panel',
    category: 'Panel',
    key: 'm',
    mod: true,
    shift: true,
  },
  search: {
    id: 'graph.search',
    label: 'Search Nodes',
    category: 'Navigation',
    key: 'k',
    mod: true,
  },
  openProject: {
    id: 'project.open',
    label: 'Open Project Folder',
    category: 'Project',
    key: 'o',
    mod: true,
  },
  rescan: {
    id: 'project.rescan',
    label: 'Refresh Project Graph',
    category: 'Project',
    key: 'r',
    mod: true,
  },
  fitView: {
    id: 'graph.fitView',
    label: 'Filter Visible Nodes',
    category: 'Navigation',
    key: 'f',
    mod: true,
  },
  toggleDiff: {
    id: 'diff.toggleInspector',
    label: 'Toggle Inspector',
    category: 'View',
    key: 'F9',
  },
  navBack: {
    id: 'nav.back',
    label: 'Go Back in Pinned Stops',
    category: 'Navigation',
    key: 'ArrowLeft',
    alt: true,
  },
  navForward: {
    id: 'nav.forward',
    label: 'Go Forward in Pinned Stops',
    category: 'Navigation',
    key: 'ArrowRight',
    alt: true,
  },
  togglePin: {
    id: 'nav.togglePin',
    label: 'Pin / Unpin Breadcrumb',
    category: 'Navigation',
    key: 'p',
    alt: true,
  },
  findPath: {
    id: 'graph.findPath',
    label: 'Find Path Between Selected Nodes',
    category: 'Analysis',
    key: 'f',
    mod: true,
    shift: true,
  },
  settings: {
    id: 'app.settings',
    label: 'Open Settings',
    category: 'Shell',
    key: ',',
    mod: true,
  },
  resetLayout: {
    id: 'graph.resetLayout',
    label: 'Reset Layout',
    category: 'Graph',
    key: 'l',
    mod: true,
    shift: true,
  },
} as const satisfies Record<string, ShortcutDefinition>;

function formatKeyLabel(key: string, isMac: boolean): string {
  switch (key) {
    case 'ArrowLeft':
      return isMac ? '←' : 'Left';
    case 'ArrowRight':
      return isMac ? '→' : 'Right';
    case 'ArrowUp':
      return isMac ? '↑' : 'Up';
    case 'ArrowDown':
      return isMac ? '↓' : 'Down';
    default:
      return key.length === 1 ? key.toUpperCase() : key;
  }
}

/** Formats a shortcut definition for the current platform (`⌘⇧P` on Mac, `Ctrl+Shift+P` elsewhere). */
export function formatShortcut(
  def: ShortcutDefinition,
  isMac: boolean = isMacPlatform(),
): string {
  const keyLabel = formatKeyLabel(def.key, isMac);
  if (isMac) {
    let prefix = '';
    if (def.mod) {
      prefix += '⌘';
    }
    if (def.alt) {
      prefix += '⌥';
    }
    if (def.shift) {
      prefix += '⇧';
    }
    return `${prefix}${keyLabel}`;
  }

  const parts: string[] = [];
  if (def.mod) {
    parts.push('Ctrl');
  }
  if (def.alt) {
    parts.push('Alt');
  }
  if (def.shift) {
    parts.push('Shift');
  }
  parts.push(keyLabel);
  return parts.join('+');
}

/** Returns true when a KeyboardEvent matches the given shortcut definition exactly. */
export function matchesShortcut(
  event: KeyboardEvent,
  def: ShortcutDefinition,
): boolean {
  const wantsMod = Boolean(def.mod);
  const wantsShift = Boolean(def.shift);
  const wantsAlt = Boolean(def.alt);

  const hasMod = event.metaKey || event.ctrlKey;
  if (hasMod !== wantsMod) {
    return false;
  }
  if (event.shiftKey !== wantsShift) {
    return false;
  }
  if (event.altKey !== wantsAlt) {
    return false;
  }

  return event.key.toLowerCase() === def.key.toLowerCase();
}
