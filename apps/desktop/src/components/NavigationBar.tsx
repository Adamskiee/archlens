import { useEffect, useRef, useState } from 'react';
import type { BreadcrumbItem } from '../utils/navigationHistory';
import type { SavedView } from '../utils/savedViews';

export interface NavigationBarProps {
  breadcrumbs: BreadcrumbItem[];
  canBack: boolean;
  canForward: boolean;
  savedViews: SavedView[];
  hasProject: boolean;
  canPinBreadcrumb?: boolean;
  isCurrentPinned?: boolean;
  onBack: () => void;
  onForward: () => void;
  onJumpBreadcrumb: (index: number) => void;
  onPinBreadcrumb?: () => void;
  onClearBreadcrumbs?: () => void;
  onSaveView: (name: string) => void;
  onOpenSavedView: (view: SavedView) => void;
  onRenameSavedView: (id: string, name: string) => void;
  onDeleteSavedView: (id: string) => void;
  initialPopoverOpen?: boolean;
}

/**
 * Compact exploration navigation bar with Back/Forward history controls,
 * opt-in pinned breadcrumb trail with Pin/Clear controls, and a per-repository
 * Saved Views popover.
 */
export function NavigationBar({
  breadcrumbs,
  canBack,
  canForward,
  savedViews,
  hasProject,
  canPinBreadcrumb = false,
  isCurrentPinned = false,
  onBack,
  onForward,
  onJumpBreadcrumb,
  onPinBreadcrumb,
  onClearBreadcrumbs,
  onSaveView,
  onOpenSavedView,
  onRenameSavedView,
  onDeleteSavedView,
  initialPopoverOpen = false,
}: NavigationBarProps) {
  const [popoverOpen, setPopoverOpen] = useState(initialPopoverOpen);
  const [newViewName, setNewViewName] = useState('');
  const [editingViewId, setEditingViewId] = useState<string | null>(null);
  const [editingName, setEditingName] = useState('');
  const anchorRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!popoverOpen) {
      return;
    }
    const onMouseDown = (event: MouseEvent) => {
      const target = event.target;
      if (anchorRef.current && target instanceof Node && !anchorRef.current.contains(target)) {
        setPopoverOpen(false);
        setEditingViewId(null);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setPopoverOpen(false);
        setEditingViewId(null);
      }
    };
    document.addEventListener('mousedown', onMouseDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onMouseDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [popoverOpen]);

  const handleSaveSubmit = () => {
    const trimmed = newViewName.trim();
    if (!trimmed) {
      return;
    }
    onSaveView(trimmed);
    setNewViewName('');
  };

  const startRename = (view: SavedView) => {
    setEditingViewId(view.id);
    setEditingName(view.name);
  };

  const commitRename = () => {
    if (!editingViewId) {
      return;
    }
    const trimmed = editingName.trim();
    if (trimmed) {
      onRenameSavedView(editingViewId, trimmed);
    }
    setEditingViewId(null);
    setEditingName('');
  };

  const cancelRename = () => {
    setEditingViewId(null);
    setEditingName('');
  };

  if (!hasProject) {
    return null;
  }

  return (
    <div className="arch-nav-bar" role="region" aria-label="Navigation bar">
      <div className="arch-nav-history" role="group" aria-label="Navigation history">
        <button
          type="button"
          className="arch-nav-btn"
          aria-label="Go back"
          title="Go back (Alt+Left)"
          onClick={onBack}
          disabled={!canBack}
        >
          ←
        </button>
        <button
          type="button"
          className="arch-nav-btn"
          aria-label="Go forward"
          title="Go forward (Alt+Right)"
          onClick={onForward}
          disabled={!canForward}
        >
          →
        </button>
      </div>

      <nav className="arch-breadcrumbs" aria-label="Exploration breadcrumbs">
        {breadcrumbs.length === 0 ? (
          <span className="arch-breadcrumb-empty">Pin views to build a trail</span>
        ) : (
          <ol className="arch-breadcrumb-list">
            {breadcrumbs.map((crumb, idx) => (
              <li key={`${crumb.index}-${crumb.key}`} className="arch-breadcrumb-item">
                {idx > 0 && (
                  <span className="arch-breadcrumb-sep" aria-hidden="true">
                    /
                  </span>
                )}
                {crumb.isCurrent ? (
                  <span className="arch-breadcrumb-current" aria-current="page">
                    {crumb.label}
                  </span>
                ) : (
                  <button
                    type="button"
                    className="arch-breadcrumb-btn"
                    title={`Jump to ${crumb.label}`}
                    onClick={() => onJumpBreadcrumb(crumb.index)}
                  >
                    {crumb.label}
                  </button>
                )}
              </li>
            ))}
          </ol>
        )}
      </nav>

      <div className="arch-breadcrumb-actions" role="group" aria-label="Breadcrumb controls">
        <button
          type="button"
          className={
            isCurrentPinned
              ? 'arch-breadcrumb-action arch-breadcrumb-action--active'
              : 'arch-breadcrumb-action'
          }
          aria-label={
            isCurrentPinned
              ? 'Unpin current view from breadcrumbs'
              : 'Pin current view to breadcrumbs'
          }
          aria-pressed={isCurrentPinned}
          title={isCurrentPinned ? 'Unpin from trail (Alt+P)' : 'Pin to trail (Alt+P)'}
          onClick={onPinBreadcrumb}
          disabled={!canPinBreadcrumb || !onPinBreadcrumb}
        >
          {isCurrentPinned ? 'Unpin' : 'Pin'}
        </button>
        {breadcrumbs.length > 0 && (
          <button
            type="button"
            className="arch-breadcrumb-action arch-breadcrumb-action--clear"
            aria-label="Clear breadcrumbs"
            title="Clear breadcrumbs (Alt+Shift+C)"
            onClick={onClearBreadcrumbs}
            disabled={!onClearBreadcrumbs}
          >
            Clear
          </button>
        )}
      </div>

      <div className="arch-saved-views-anchor" ref={anchorRef}>
        <button
          type="button"
          className={popoverOpen ? 'arch-btn arch-btn--active' : 'arch-btn'}
          aria-expanded={popoverOpen}
          aria-haspopup="true"
          onClick={() => {
            setPopoverOpen((prev) => !prev);
            setEditingViewId(null);
          }}
        >
          {savedViews.length > 0 ? `Saved Views (${savedViews.length})` : 'Saved Views'}
        </button>

        {popoverOpen && (
          <div className="arch-saved-views-popover" role="dialog" aria-label="Saved views">
            <div className="arch-saved-views-form">
              <input
                type="text"
                className="arch-saved-views-input"
                aria-label="New saved view name"
                placeholder="Name current view…"
                value={newViewName}
                onChange={(event) => setNewViewName(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === 'Enter') {
                    event.preventDefault();
                    handleSaveSubmit();
                  }
                }}
              />
              <button
                type="button"
                className="arch-btn arch-btn--primary"
                onClick={handleSaveSubmit}
                disabled={!newViewName.trim()}
              >
                Save
              </button>
            </div>

            {savedViews.length === 0 ? (
              <p className="arch-saved-views-empty">No saved views for this repository yet.</p>
            ) : (
              <ul className="arch-saved-views-list" aria-label="Saved view list">
                {savedViews.map((view) => (
                  <li key={view.id} className="arch-saved-views-row">
                    {editingViewId === view.id ? (
                      <div className="arch-saved-views-edit">
                        <input
                          type="text"
                          className="arch-saved-views-input"
                          aria-label={`Rename ${view.name}`}
                          value={editingName}
                          onChange={(event) => setEditingName(event.target.value)}
                          onKeyDown={(event) => {
                            if (event.key === 'Enter') {
                              event.preventDefault();
                              commitRename();
                            } else if (event.key === 'Escape') {
                              event.preventDefault();
                              cancelRename();
                            }
                          }}
                        />
                        <button
                          type="button"
                          className="arch-saved-views-action"
                          onClick={commitRename}
                          disabled={!editingName.trim()}
                        >
                          Save
                        </button>
                        <button
                          type="button"
                          className="arch-saved-views-action"
                          onClick={cancelRename}
                        >
                          Cancel
                        </button>
                      </div>
                    ) : (
                      <>
                        <button
                          type="button"
                          className="arch-saved-views-open"
                          title={`Open saved view: ${view.name}`}
                          onClick={() => {
                            onOpenSavedView(view);
                            setPopoverOpen(false);
                          }}
                        >
                          <span className="arch-saved-views-name">{view.name}</span>
                          {view.focus.active && (
                            <span className="arch-saved-views-tag">Focus</span>
                          )}
                        </button>
                        <button
                          type="button"
                          className="arch-saved-views-action"
                          aria-label={`Rename ${view.name}`}
                          onClick={() => startRename(view)}
                        >
                          Rename
                        </button>
                        <button
                          type="button"
                          className="arch-saved-views-action arch-saved-views-action--danger"
                          aria-label={`Delete ${view.name}`}
                          onClick={() => onDeleteSavedView(view.id)}
                        >
                          Delete
                        </button>
                      </>
                    )}
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
