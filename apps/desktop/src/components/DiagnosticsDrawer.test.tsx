import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { DiagnosticsDrawer } from './DiagnosticsDrawer';
import type { ScanDiagnostic } from '../api/tauri';

const sampleDiagnostics: ScanDiagnostic[] = [
  {
    severity: 'error',
    adapter: 'typescript',
    path: 'src/broken.ts',
    message: 'syntax error near token',
  },
  {
    severity: 'warning',
    adapter: 'laravel',
    path: 'routes/web.php',
    message: 'dynamic route skipped',
  },
];

describe('DiagnosticsDrawer', () => {
  it('renders nothing when closed', () => {
    const html = renderToStaticMarkup(
      <DiagnosticsDrawer
        open={false}
        diagnostics={sampleDiagnostics}
        loading={false}
        error={null}
        onClose={vi.fn()}
      />,
    );
    expect(html).toBe('');
  });

  it('renders severity counts and diagnostic entries when open', () => {
    const html = renderToStaticMarkup(
      <DiagnosticsDrawer
        open
        diagnostics={sampleDiagnostics}
        loading={false}
        error={null}
        onClose={vi.fn()}
      />,
    );
    expect(html).toContain('Diagnostics (2)');
    expect(html).toContain('role="group"');
    expect(html).not.toContain('role="tablist"');
    expect(html).toContain('aria-pressed="true"');
    expect(html).toContain('aria-pressed="false"');
    expect(html).toContain('Errors (1)');
    expect(html).toContain('Warnings (1)');
    expect(html).toContain('typescript');
    expect(html).toContain('src/broken.ts');
    expect(html).toContain('syntax error near token');
    expect(html).toContain('laravel');
    expect(html).toContain('routes/web.php');
    expect(html).toContain('dynamic route skipped');
  });

  it('renders empty state when there are no diagnostics', () => {
    const html = renderToStaticMarkup(
      <DiagnosticsDrawer open diagnostics={[]} loading={false} error={null} onClose={vi.fn()} />,
    );
    expect(html).toContain('aria-live="polite"');
    expect(html).toContain('No diagnostics reported for this scan.');
  });

  it('renders polite live loading message with typographic ellipsis', () => {
    const html = renderToStaticMarkup(
      <DiagnosticsDrawer open diagnostics={[]} loading error={null} onClose={vi.fn()} />,
    );
    expect(html).toContain('aria-live="polite"');
    expect(html).toContain('Loading diagnostics…');
  });
});
