import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { RemovedFilesBar } from './RemovedFilesBar';

describe('RemovedFilesBar', () => {
  it('renders nothing when no files were removed', () => {
    const html = renderToStaticMarkup(<RemovedFilesBar baseRef="main" removedFiles={[]} />);
    expect(html).toBe('');
  });

  it('renders removed file count and toggle button', () => {
    const html = renderToStaticMarkup(
      <RemovedFilesBar
        baseRef="main"
        removedFiles={['app/Models/Legacy.php', 'routes/old.php']}
      />,
    );
    expect(html).toContain('−2 removed');
    expect(html).toContain('2 removed files vs main');
    expect(html).toContain('aria-expanded="false"');
  });

  it('expands to list removed file paths when toggled', async () => {
    vi.resetModules();
    vi.doMock('react', async () => {
      const actual = await vi.importActual<typeof import('react')>('react');
      return {
        ...actual,
        useState: () => [true, vi.fn()],
      };
    });
    const { RemovedFilesBar: ExpandedBar } = await import('./RemovedFilesBar');
    const html = renderToStaticMarkup(
      <ExpandedBar baseRef="origin/main" removedFiles={['app/Models/Legacy.php']} />,
    );
    expect(html).toContain('aria-expanded="true"');
    expect(html).toContain('1 removed file vs origin/main');
    expect(html).toContain('app/Models/Legacy.php');
    vi.doUnmock('react');
  });
});
