import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it, vi } from 'vitest';
import type { SavedView } from '../utils/savedViews';
import { NavigationBar } from './NavigationBar';

const sampleSavedViews: SavedView[] = [
  {
    id: 'view-1',
    name: 'Checkout Focus',
    selectedNodeId: 'svc:checkout',
    focus: {
      active: true,
      anchorNodeId: 'svc:checkout',
      pinnedNodeIds: ['db:orders'],
      prunedNodeIds: [],
    },
    createdAt: '2026-12-30T00:00:00.000Z',
  },
  {
    id: 'view-2',
    name: 'Auth Overview',
    selectedNodeId: 'svc:auth',
    focus: {
      active: false,
      anchorNodeId: null,
      pinnedNodeIds: [],
      prunedNodeIds: [],
    },
    createdAt: '2026-12-30T00:01:00.000Z',
  },
];

describe('NavigationBar', () => {
  it('renders nothing when no project is open', () => {
    const html = renderToStaticMarkup(
      <NavigationBar
        breadcrumbs={[]}
        canBack={false}
        canForward={false}
        savedViews={[]}
        hasProject={false}
        onBack={vi.fn()}
        onForward={vi.fn()}
        onJumpBreadcrumb={vi.fn()}
        onSaveView={vi.fn()}
        onOpenSavedView={vi.fn()}
        onRenameSavedView={vi.fn()}
        onDeleteSavedView={vi.fn()}
      />,
    );
    expect(html).toBe('');
  });

  it('renders Back/Forward controls with tooltips, disabled states, and breadcrumbs', () => {
    const html = renderToStaticMarkup(
      <NavigationBar
        breadcrumbs={[
          { index: 0, key: 'root', label: 'Full Map', isCurrent: false },
          { index: 1, key: 'svc:orders', label: 'OrdersService', isCurrent: true },
        ]}
        canBack={true}
        canForward={false}
        savedViews={sampleSavedViews}
        hasProject={true}
        onBack={vi.fn()}
        onForward={vi.fn()}
        onJumpBreadcrumb={vi.fn()}
        onSaveView={vi.fn()}
        onOpenSavedView={vi.fn()}
        onRenameSavedView={vi.fn()}
        onDeleteSavedView={vi.fn()}
      />,
    );

    expect(html).toContain('aria-label="Go back"');
    expect(html).toContain('title="Go back (Alt+Left)"');
    expect(html).toContain('aria-label="Go forward"');
    expect(html).toContain('title="Go forward (Alt+Right)"');
    expect(html).toContain('disabled=""');
    expect(html).toContain('aria-label="Exploration breadcrumbs"');
    expect(html).toContain('Full Map');
    expect(html).toContain('OrdersService');
    expect(html).toContain('aria-current="page"');
    expect(html).toContain('Saved Views (2)');
  });

  it('renders saved views popover with save form, open buttons, rename, and delete actions', () => {
    const html = renderToStaticMarkup(
      <NavigationBar
        breadcrumbs={[{ index: 0, key: 'root', label: 'Full Map', isCurrent: true }]}
        canBack={false}
        canForward={false}
        savedViews={sampleSavedViews}
        hasProject={true}
        onBack={vi.fn()}
        onForward={vi.fn()}
        onJumpBreadcrumb={vi.fn()}
        onSaveView={vi.fn()}
        onOpenSavedView={vi.fn()}
        onRenameSavedView={vi.fn()}
        onDeleteSavedView={vi.fn()}
        initialPopoverOpen={true}
      />,
    );

    expect(html).toContain('role="dialog"');
    expect(html).toContain('aria-label="Saved views"');
    expect(html).toContain('aria-label="New saved view name"');
    expect(html).toContain('Checkout Focus');
    expect(html).toContain('Focus');
    expect(html).toContain('Auth Overview');
    expect(html).toContain('aria-label="Rename Checkout Focus"');
    expect(html).toContain('aria-label="Delete Checkout Focus"');
  });

  it('renders an empty state inside the popover when no views are saved', () => {
    const html = renderToStaticMarkup(
      <NavigationBar
        breadcrumbs={[]}
        canBack={false}
        canForward={false}
        savedViews={[]}
        hasProject={true}
        onBack={vi.fn()}
        onForward={vi.fn()}
        onJumpBreadcrumb={vi.fn()}
        onSaveView={vi.fn()}
        onOpenSavedView={vi.fn()}
        onRenameSavedView={vi.fn()}
        onDeleteSavedView={vi.fn()}
        initialPopoverOpen={true}
      />,
    );

    expect(html).toContain('No saved views for this repository yet.');
    expect(html).toContain('Pin views to build a trail');
    expect(html).not.toContain('aria-label="Clear breadcrumbs"');
  });

  it('renders Pin and Clear breadcrumb controls with proper aria attributes and titles', () => {
    const htmlUnpinned = renderToStaticMarkup(
      <NavigationBar
        breadcrumbs={[]}
        canBack={false}
        canForward={false}
        savedViews={[]}
        hasProject={true}
        canPinBreadcrumb={true}
        isCurrentPinned={false}
        onBack={vi.fn()}
        onForward={vi.fn()}
        onJumpBreadcrumb={vi.fn()}
        onPinBreadcrumb={vi.fn()}
        onClearBreadcrumbs={vi.fn()}
        onSaveView={vi.fn()}
        onOpenSavedView={vi.fn()}
        onRenameSavedView={vi.fn()}
        onDeleteSavedView={vi.fn()}
      />,
    );

    expect(htmlUnpinned).toContain('Pin views to build a trail');
    expect(htmlUnpinned).toContain('aria-label="Pin current view to breadcrumbs"');
    expect(htmlUnpinned).toContain('title="Pin to trail (Alt+P)"');
    expect(htmlUnpinned).toContain('aria-pressed="false"');
    expect(htmlUnpinned).not.toContain('aria-label="Clear breadcrumbs"');

    const htmlPinned = renderToStaticMarkup(
      <NavigationBar
        breadcrumbs={[
          { index: 0, key: 'svc:orders', label: 'OrdersService', isCurrent: true },
        ]}
        canBack={true}
        canForward={false}
        savedViews={[]}
        hasProject={true}
        canPinBreadcrumb={true}
        isCurrentPinned={true}
        onBack={vi.fn()}
        onForward={vi.fn()}
        onJumpBreadcrumb={vi.fn()}
        onPinBreadcrumb={vi.fn()}
        onClearBreadcrumbs={vi.fn()}
        onSaveView={vi.fn()}
        onOpenSavedView={vi.fn()}
        onRenameSavedView={vi.fn()}
        onDeleteSavedView={vi.fn()}
      />,
    );

    expect(htmlPinned).toContain('aria-label="Unpin current view from breadcrumbs"');
    expect(htmlPinned).toContain('title="Unpin from trail (Alt+P)"');
    expect(htmlPinned).toContain('aria-pressed="true"');
    expect(htmlPinned).toContain('>Unpin<');
    expect(htmlPinned).toContain('aria-label="Clear breadcrumbs"');
    expect(htmlPinned).toContain('title="Clear breadcrumbs (Alt+Shift+C)"');
  });
});
