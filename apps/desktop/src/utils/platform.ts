type PlatformInfo = Partial<Pick<Navigator, 'userAgent' | 'platform'>>;

/** Returns true when running on macOS/iOS so shortcut hints use Command (⌘). */
export function isMacPlatform(nav?: PlatformInfo): boolean {
  const source = nav ?? (typeof navigator !== 'undefined' ? navigator : undefined);
  if (!source) {
    return false;
  }
  const value = `${source.platform ?? ''} ${source.userAgent ?? ''}`;
  return /mac|iphone|ipad|ipod/i.test(value);
}

/** Formats a cross-platform primary-modifier shortcut label (e.g. `⌘K` or `Ctrl+K`). */
export function formatModShortcut(key: string, isMac: boolean = isMacPlatform()): string {
  const normalized = key.length === 1 ? key.toUpperCase() : key;
  return isMac ? `⌘${normalized}` : `Ctrl+${normalized}`;
}
