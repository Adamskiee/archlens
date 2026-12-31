import { isValidElement, type ReactElement, type ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import { ActivityBar } from './ActivityBar';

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

describe('ActivityBar', () => {
  it('renders accessible icon buttons with aria-label, title, and aria-pressed state', () => {
    const html = renderToStaticMarkup(
      <ActivityBar
        activeView="explorer"
        sidebarOpen
        panelOpen
        activePanelTab="diagnostics"
        diagnosticCount={4}
        hasProject
        onSelectView={vi.fn()}
        onTogglePanelTab={vi.fn()}
        onOpenSettings={vi.fn()}
        onOpenCommandPalette={vi.fn()}
      />,
    );

    expect(html).toContain('aria-label="Activity bar"');
    expect(html).toContain('aria-label="Explorer &amp; Filters"');
    expect(html).toContain('aria-label="Git Diff"');
    expect(html).toContain('aria-label="Saved Views &amp; History"');
    expect(html).toContain('aria-label="Diagnostics Panel"');
    expect(html).toContain('aria-label="Watch Activity Panel"');
    expect(html).toContain('aria-label="Command Palette"');
    expect(html).toContain('aria-label="Settings"');
    expect(html).toContain('aria-pressed="true"');
    expect(html).toContain('>4</span>');
  });

  it('caps diagnostic badge at 99+', () => {
    const html = renderToStaticMarkup(
      <ActivityBar
        activeView="explorer"
        sidebarOpen={false}
        panelOpen={false}
        activePanelTab="diagnostics"
        diagnosticCount={142}
        hasProject
        onSelectView={vi.fn()}
        onTogglePanelTab={vi.fn()}
        onOpenSettings={vi.fn()}
        onOpenCommandPalette={vi.fn()}
      />,
    );

    expect(html).toContain('>99+</span>');
  });

  it('dispatches view selection, panel tab toggle, command palette, and settings callbacks', () => {
    const onSelectView = vi.fn();
    const onTogglePanelTab = vi.fn();
    const onOpenSettings = vi.fn();
    const onOpenCommandPalette = vi.fn();

    const tree = ActivityBar({
      activeView: 'explorer',
      sidebarOpen: false,
      panelOpen: false,
      activePanelTab: 'diagnostics',
      diagnosticCount: 0,
      hasProject: true,
      onSelectView,
      onTogglePanelTab,
      onOpenSettings,
      onOpenCommandPalette,
    });

    const buttons = findAllElements(tree, (el) => el.type === 'button');
    expect(buttons.length).toBe(7);

    // Verify every button has aria-label and title for icon-only accessibility
    for (const btn of buttons) {
      expect(typeof btn.props['aria-label']).toBe('string');
      expect((btn.props['aria-label'] as string).length).toBeGreaterThan(0);
      expect(typeof btn.props.title).toBe('string');
      expect((btn.props.title as string).length).toBeGreaterThan(0);
    }

    (buttons[0].props.onClick as () => void)();
    (buttons[1].props.onClick as () => void)();
    (buttons[2].props.onClick as () => void)();
    (buttons[3].props.onClick as () => void)();
    (buttons[4].props.onClick as () => void)();
    (buttons[5].props.onClick as () => void)();
    (buttons[6].props.onClick as () => void)();

    expect(onSelectView).toHaveBeenNthCalledWith(1, 'explorer');
    expect(onSelectView).toHaveBeenNthCalledWith(2, 'diff');
    expect(onSelectView).toHaveBeenNthCalledWith(3, 'views');
    expect(onTogglePanelTab).toHaveBeenNthCalledWith(1, 'diagnostics');
    expect(onTogglePanelTab).toHaveBeenNthCalledWith(2, 'watch');
    expect(onOpenCommandPalette).toHaveBeenCalledTimes(1);
    expect(onOpenSettings).toHaveBeenCalledTimes(1);
  });

  it('disables project-scoped panel toggles when no project is open', () => {
    const tree = ActivityBar({
      activeView: 'explorer',
      sidebarOpen: false,
      panelOpen: false,
      activePanelTab: 'diagnostics',
      diagnosticCount: 0,
      hasProject: false,
      onSelectView: vi.fn(),
      onTogglePanelTab: vi.fn(),
      onOpenSettings: vi.fn(),
      onOpenCommandPalette: vi.fn(),
    });

    const buttons = findAllElements(tree, (el) => el.type === 'button');
    const diagnosticsBtn = buttons.find((btn) => btn.props['aria-label'] === 'Diagnostics Panel');
    const watchBtn = buttons.find((btn) => btn.props['aria-label'] === 'Watch Activity Panel');
    expect(diagnosticsBtn?.props.disabled).toBe(true);
    expect(watchBtn?.props.disabled).toBe(true);
  });
});
