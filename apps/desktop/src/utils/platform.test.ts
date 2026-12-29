import { describe, expect, it } from 'vitest';
import { formatModShortcut, isMacPlatform } from './platform';

describe('platform shortcuts', () => {
  it('detects macOS from userAgent or platform', () => {
    expect(isMacPlatform({ userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X)', platform: 'MacIntel' })).toBe(true);
    expect(isMacPlatform({ userAgent: 'Mozilla/5.0 (X11; Linux x86_64)', platform: 'Linux x86_64' })).toBe(false);
    expect(isMacPlatform({ userAgent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)', platform: 'Win32' })).toBe(false);
  });

  it('formats modifier shortcuts for macOS and Linux/Windows', () => {
    expect(formatModShortcut('k', true)).toBe('⌘K');
    expect(formatModShortcut('k', false)).toBe('Ctrl+K');
    expect(formatModShortcut(',', true)).toBe('⌘,');
    expect(formatModShortcut(',', false)).toBe('Ctrl+,');
  });
});
