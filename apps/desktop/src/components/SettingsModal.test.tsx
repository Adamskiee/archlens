import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { SettingsModal } from './SettingsModal';

describe('SettingsModal', () => {
  it('returns empty HTML when closed', () => {
    const html = renderToStaticMarkup(
      <SettingsModal
        open={false}
        editorCommand="code"
        onEditorCommandChange={vi.fn()}
        themePalette="aqua"
        onThemePaletteChange={vi.fn()}
        colorScheme="system"
        onColorSchemeChange={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(html).toBe('');
  });

  it('renders accessible dialog with theme selector, editor select, preset options, and custom option when open', () => {
    const html = renderToStaticMarkup(
      <SettingsModal
        open
        editorCommand="code"
        onEditorCommandChange={vi.fn()}
        themePalette="aqua"
        onThemePaletteChange={vi.fn()}
        colorScheme="system"
        onColorSchemeChange={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(html).toContain('role="dialog"');
    expect(html).toContain('aria-modal="true"');
    expect(html).toContain('aria-label="Settings"');
    expect(html).toContain('id="arch-settings-theme-select"');
    expect(html).toContain('2027 Aqua Splash');
    expect(html).toContain('Neutral / High Contrast');
    expect(html).toContain('id="arch-settings-color-scheme-select"');
    expect(html).toContain('System');
    expect(html).toContain('Dark');
    expect(html).toContain('Light');
    expect(html).toContain('<select');
    expect(html).toContain('VS Code (code)');
    expect(html).toContain('Cursor (cursor)');
    expect(html).toContain('PhpStorm (phpstorm)');
    expect(html).toContain('Zed (zed)');
    expect(html).toContain('Custom command…');
    expect(html).not.toContain('arch-editor-custom-input');
  });

  it('renders custom command input with spellCheck disabled and autoComplete off for non-preset values', () => {
    const html = renderToStaticMarkup(
      <SettingsModal
        open
        editorCommand="nvim +{line} {file}"
        onEditorCommandChange={vi.fn()}
        themePalette="neutral"
        onThemePaletteChange={vi.fn()}
        colorScheme="light"
        onColorSchemeChange={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(html).toContain('arch-editor-custom-input');
    expect(html).toContain('spellCheck="false"');
    expect(html).toContain('autoComplete="off"');
    expect(html).toContain('value="nvim +{line} {file}"');
    expect(html).toContain('value="neutral" selected=""');
    expect(html).toContain('value="light" selected=""');
  });
});
