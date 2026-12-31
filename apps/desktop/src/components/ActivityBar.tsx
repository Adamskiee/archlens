import { formatShortcut, SHORTCUTS } from '../utils/shortcuts';
import {
  IconActivity,
  IconBookmark,
  IconCommand,
  IconDiagnostics,
  IconGitDiff,
  IconLayers,
  IconSettings,
} from './Icons';

export type SidebarView = 'explorer' | 'diff' | 'views';
export type BottomPanelTab = 'diagnostics' | 'removed' | 'watch';

export interface ActivityBarProps {
  activeView: SidebarView;
  sidebarOpen: boolean;
  panelOpen: boolean;
  activePanelTab: BottomPanelTab;
  diagnosticCount: number;
  hasProject: boolean;
  onSelectView: (view: SidebarView) => void;
  onTogglePanelTab: (tab: BottomPanelTab) => void;
  onOpenSettings: () => void;
  onOpenCommandPalette: () => void;
}

/** Narrow VS Code-style vertical activity bar switching sidebar views and bottom panel tabs. */
export function ActivityBar({
  activeView,
  sidebarOpen,
  panelOpen,
  activePanelTab,
  diagnosticCount,
  hasProject,
  onSelectView,
  onTogglePanelTab,
  onOpenSettings,
  onOpenCommandPalette,
}: ActivityBarProps) {
  const isViewActive = (view: SidebarView) => sidebarOpen && activeView === view;
  const isPanelActive = (tab: BottomPanelTab) => panelOpen && activePanelTab === tab;

  return (
    <nav className="arch-activity-bar" aria-label="Activity bar">
      <div className="arch-activity-group">
        <button
          type="button"
          className={
            isViewActive('explorer')
              ? 'arch-activity-btn arch-activity-btn--active'
              : 'arch-activity-btn'
          }
          aria-label="Explorer & Filters"
          aria-pressed={isViewActive('explorer')}
          title={`Explorer & Filters (${formatShortcut(SHORTCUTS.viewExplorer)})`}
          onClick={() => onSelectView('explorer')}
        >
          <IconLayers size={18} />
        </button>

        <button
          type="button"
          className={
            isViewActive('diff')
              ? 'arch-activity-btn arch-activity-btn--active'
              : 'arch-activity-btn'
          }
          aria-label="Git Diff"
          aria-pressed={isViewActive('diff')}
          title={`Git Diff (${formatShortcut(SHORTCUTS.viewDiff)})`}
          onClick={() => onSelectView('diff')}
        >
          <IconGitDiff size={18} />
        </button>

        <button
          type="button"
          className={
            isViewActive('views')
              ? 'arch-activity-btn arch-activity-btn--active'
              : 'arch-activity-btn'
          }
          aria-label="Saved Views & History"
          aria-pressed={isViewActive('views')}
          title="Saved Views & History"
          onClick={() => onSelectView('views')}
        >
          <IconBookmark size={18} />
        </button>

        <button
          type="button"
          className={
            isPanelActive('diagnostics')
              ? 'arch-activity-btn arch-activity-btn--active'
              : 'arch-activity-btn'
          }
          aria-label="Diagnostics Panel"
          aria-pressed={isPanelActive('diagnostics')}
          disabled={!hasProject}
          title={`Diagnostics Panel (${formatShortcut(SHORTCUTS.viewDiagnostics)})`}
          onClick={() => onTogglePanelTab('diagnostics')}
        >
          <IconDiagnostics size={18} />
          {diagnosticCount > 0 && (
            <span className="arch-activity-badge" aria-hidden="true">
              {diagnosticCount > 99 ? '99+' : diagnosticCount}
            </span>
          )}
        </button>

        <button
          type="button"
          className={
            isPanelActive('watch')
              ? 'arch-activity-btn arch-activity-btn--active'
              : 'arch-activity-btn'
          }
          aria-label="Watch Activity Panel"
          aria-pressed={isPanelActive('watch')}
          disabled={!hasProject}
          title="Watch Activity Panel"
          onClick={() => onTogglePanelTab('watch')}
        >
          <IconActivity size={18} />
        </button>
      </div>

      <div className="arch-activity-group arch-activity-group--bottom">
        <button
          type="button"
          className="arch-activity-btn"
          aria-label="Command Palette"
          title={`Command Palette (${formatShortcut(SHORTCUTS.commandPalette)})`}
          onClick={onOpenCommandPalette}
        >
          <IconCommand size={18} />
        </button>

        <button
          type="button"
          className="arch-activity-btn"
          aria-label="Settings"
          title={`Settings (${formatShortcut(SHORTCUTS.settings)})`}
          onClick={onOpenSettings}
        >
          <IconSettings size={18} />
        </button>
      </div>
    </nav>
  );
}
