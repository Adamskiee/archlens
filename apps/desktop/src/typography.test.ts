// @ts-expect-error -- Vitest runs in Node; tsconfig omits @types/node for browser sources
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

function readDesktopFile(relativePath: string): string {
  return readFileSync(new URL(`../${relativePath}`, import.meta.url), 'utf8');
}

describe('desktop typography bundling', () => {
  it('imports bundled Allo and JetBrains Mono variable fonts in main.tsx', () => {
    const main = readDesktopFile('src/main.tsx');
    expect(main).toContain("import 'allo-font';");
    expect(main).toContain("import '@fontsource-variable/jetbrains-mono';");
  });

  it('defines Allo roundness tokens and monospace pairing without external font URLs', () => {
    const css = readDesktopFile('src/index.css');
    const html = readDesktopFile('index.html');

    expect(css).toContain("--font-sans: 'Allo'");
    expect(css).toContain("--font-mono: 'JetBrains Mono Variable'");

    const denseMatch = css.match(/--font-rond-dense:\s*(\d+);/);
    const headingMatch = css.match(/--font-rond-heading:\s*(\d+);/);
    expect(denseMatch).not.toBeNull();
    expect(headingMatch).not.toBeNull();

    const dense = Number(denseMatch?.[1]);
    const heading = Number(headingMatch?.[1]);
    expect(dense).toBeGreaterThanOrEqual(10);
    expect(dense).toBeLessThanOrEqual(20);
    expect(heading).toBeGreaterThanOrEqual(25);
    expect(heading).toBeLessThanOrEqual(40);

    expect(css).toContain('font-variant-numeric: tabular-nums;');
    expect(css).not.toMatch(/fonts\.googleapis\.com|fonts\.gstatic\.com/);
    expect(html).not.toMatch(/fonts\.googleapis\.com|fonts\.gstatic\.com/);
    expect(css).not.toContain('ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;\n  font-size');
  });

  it('allows self-hosted and inlined data fonts in Tauri CSP', () => {
    const conf = JSON.parse(readDesktopFile('src-tauri/tauri.conf.json')) as {
      app: { security: { csp: string; devCsp: string } };
    };
    expect(conf.app.security.csp).toContain("font-src 'self' data:");
    expect(conf.app.security.devCsp).toContain("font-src 'self' data: http://localhost:5173");
  });
});
