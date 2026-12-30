// @ts-expect-error -- Vitest runs in Node; tsconfig omits @types/node for browser sources
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

function readIndexCss(): string {
  return readFileSync(new URL('../index.css', import.meta.url), 'utf8');
}

function parseTokens(block: string): Record<string, string> {
  const tokens: Record<string, string> = {};
  for (const match of block.matchAll(/(--[a-z0-9-]+)\s*:\s*([^;]+);/gi)) {
    tokens[match[1]] = match[2].trim();
  }
  return tokens;
}

function extractBlockAfter(source: string, marker: string, startFrom = 0): { block: string; endIndex: number } {
  const markerIndex = source.indexOf(marker, startFrom);
  if (markerIndex === -1) {
    throw new Error(`Could not find CSS marker: ${marker}`);
  }
  const openBrace = source.indexOf('{', markerIndex);
  if (openBrace === -1) {
    throw new Error(`Could not find opening brace after: ${marker}`);
  }
  let depth = 0;
  for (let i = openBrace; i < source.length; i += 1) {
    if (source[i] === '{') {
      depth += 1;
    } else if (source[i] === '}') {
      depth -= 1;
      if (depth === 0) {
        return { block: source.slice(openBrace + 1, i), endIndex: i + 1 };
      }
    }
  }
  throw new Error(`Unclosed CSS block after: ${marker}`);
}

function relativeLuminance(hex: string): number {
  const normalized = hex.replace('#', '');
  if (!/^[0-9a-f]{6}$/i.test(normalized)) {
    throw new Error(`Expected 6-digit hex color, received: ${hex}`);
  }
  const [r, g, b] = [0, 2, 4]
    .map((offset) => parseInt(normalized.slice(offset, offset + 2), 16) / 255)
    .map((channel) =>
      channel <= 0.03928 ? channel / 12.92 : Math.pow((channel + 0.055) / 1.055, 2.4),
    );
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrastRatio(foreground: string, background: string): number {
  const l1 = relativeLuminance(foreground);
  const l2 = relativeLuminance(background);
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

function loadThemeTokenSets() {
  const css = readIndexCss();
  const aquaDarkBlock = extractBlockAfter(css, ":root,\n[data-theme='aqua']");
  const neutralDarkBlock = extractBlockAfter(css, "[data-theme='neutral']", aquaDarkBlock.endIndex);
  const lightMedia = extractBlockAfter(css, '@media (prefers-color-scheme: light)');
  const aquaLightBlock = extractBlockAfter(lightMedia.block, ":root,\n  [data-theme='aqua']");
  const neutralLightBlock = extractBlockAfter(
    lightMedia.block,
    "[data-theme='neutral']",
    aquaLightBlock.endIndex,
  );

  return {
    'aqua-dark': parseTokens(aquaDarkBlock.block),
    'neutral-dark': parseTokens(neutralDarkBlock.block),
    'aqua-light': parseTokens(aquaLightBlock.block),
    'neutral-light': parseTokens(neutralLightBlock.block),
  };
}

describe('theme contrast and palette tokens', () => {
  it('anchors the default Aqua Splash theme in #85ced1 and preserves distinct signal colors', () => {
    const sets = loadThemeTokenSets();
    const aquaDark = sets['aqua-dark'];

    expect(aquaDark['--accent-primary'].toLowerCase()).toBe('#85ced1');
    expect(aquaDark['--border-accent'].toLowerCase()).toBe('#85ced1');
    expect(aquaDark['--focus-ring'].toLowerCase()).toBe('#85ced1');

    for (const [name, tokens] of Object.entries(sets)) {
      const signals = [
        tokens['--signal-tx'],
        tokens['--signal-lock'],
        tokens['--signal-lifecycle'],
        tokens['--signal-after-commit'],
      ];
      expect(new Set(signals).size, `${name} runtime signals must be distinct`).toBe(4);
    }
  });

  it('meets WCAG 2.2 AA contrast (4.5:1 text, 3:1 UI controls/focus) across all themes and modes', () => {
    const sets = loadThemeTokenSets();

    for (const [name, tokens] of Object.entries(sets)) {
      const textPairs: Array<[string, string]> = [
        ['--text-primary', '--bg-app'],
        ['--text-primary', '--bg-surface'],
        ['--text-primary', '--bg-elevated'],
        ['--text-secondary', '--bg-surface'],
        ['--text-secondary', '--bg-elevated'],
        ['--text-muted', '--bg-app'],
        ['--text-muted', '--bg-surface'],
        ['--text-muted', '--bg-elevated'],
        ['--accent-primary-text', '--accent-primary'],
        ['--accent-primary-text', '--accent-primary-hover'],
        ['--signal-tx', '--bg-surface'],
        ['--signal-lock', '--bg-surface'],
        ['--signal-lifecycle', '--bg-surface'],
        ['--signal-after-commit', '--bg-surface'],
        ['--error-text', '--bg-surface'],
        ['--warning-text', '--bg-surface'],
      ];

      for (const [fg, bg] of textPairs) {
        const ratio = contrastRatio(tokens[fg], tokens[bg]);
        expect(ratio, `${name}: ${fg} (${tokens[fg]}) on ${bg} (${tokens[bg]})`).toBeGreaterThanOrEqual(4.5);
      }

      const uiPairs: Array<[string, string]> = [
        ['--border-strong', '--bg-app'],
        ['--border-strong', '--bg-surface'],
        ['--border-strong', '--bg-elevated'],
        ['--border-accent', '--bg-surface'],
        ['--border-accent', '--bg-elevated'],
        ['--focus-ring', '--bg-app'],
        ['--focus-ring', '--bg-surface'],
        ['--focus-ring', '--bg-elevated'],
      ];

      for (const [fg, bg] of uiPairs) {
        const ratio = contrastRatio(tokens[fg], tokens[bg]);
        expect(ratio, `${name}: ${fg} (${tokens[fg]}) on ${bg} (${tokens[bg]})`).toBeGreaterThanOrEqual(3.0);
      }
    }
  });

  it('retains forced-colors active rules', () => {
    const css = readIndexCss();
    expect(css).toContain('@media (forced-colors: active)');
    expect(css).toContain('forced-color-adjust: auto;');
    expect(css).toContain('outline: 2px solid Highlight;');
  });
});
