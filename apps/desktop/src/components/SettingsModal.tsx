import { useEffect, useRef, type RefObject } from 'react';
import type { ColorScheme, ThemePalette } from '../utils/preferences';
import { EDITOR_OPTIONS } from '../utils/shell';

export interface SettingsModalProps {
  open: boolean;
  editorCommand: string;
  onEditorCommandChange: (command: string) => void;
  themePalette: ThemePalette;
  onThemePaletteChange: (palette: ThemePalette) => void;
  colorScheme: ColorScheme;
  onColorSchemeChange: (scheme: ColorScheme) => void;
  onClose: () => void;
  triggerRef?: RefObject<HTMLElement | null>;
}

const FOCUSABLE_SELECTOR =
  'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])';

/** Accessible modal dialog for desktop preferences such as theme and external editor command. */
export function SettingsModal({
  open,
  editorCommand,
  onEditorCommandChange,
  themePalette,
  onThemePaletteChange,
  colorScheme,
  onColorSchemeChange,
  onClose,
  triggerRef,
}: SettingsModalProps) {
  const modalRef = useRef<HTMLDivElement | null>(null);
  const selectRef = useRef<HTMLSelectElement | null>(null);
  const previousFocusRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    if (!open) {
      return;
    }
    previousFocusRef.current =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const frameId = requestAnimationFrame(() => {
      selectRef.current?.focus();
    });
    return () => {
      cancelAnimationFrame(frameId);
      const restoreTarget = triggerRef?.current ?? previousFocusRef.current;
      restoreTarget?.focus();
    };
  }, [open, triggerRef]);

  if (!open) {
    return null;
  }

  const isPreset = EDITOR_OPTIONS.some((option) => option.id === editorCommand);
  const selectValue = isPreset ? editorCommand : 'custom';

  const handleKeyDown = (event: React.KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Tab') {
      const container = modalRef.current;
      if (!container) {
        return;
      }
      const focusable = Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR));
      if (focusable.length === 0) {
        return;
      }
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      const active = document.activeElement;
      if (event.shiftKey && active === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && active === last) {
        event.preventDefault();
        first.focus();
      }
      return;
    }
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onClose();
    }
  };

  return (
    <div
      className="arch-modal-backdrop"
      role="presentation"
      onClick={onClose}
      onKeyDown={handleKeyDown}
    >
      <div
        ref={modalRef}
        className="arch-settings-modal"
        role="dialog"
        aria-modal="true"
        aria-label="Settings"
        onClick={(event) => event.stopPropagation()}
      >
        <div className="arch-settings-header">
          <h2 className="arch-inspector-title">Settings</h2>
          <button
            type="button"
            className="arch-btn arch-search-close"
            onClick={onClose}
            aria-label="Close settings"
          >
            Esc
          </button>
        </div>

        <div className="arch-settings-body">
          <div className="arch-editor-row">
            <label className="arch-editor-label" htmlFor="arch-settings-theme-select">
              Theme
            </label>
            <select
              id="arch-settings-theme-select"
              className="arch-editor-select"
              value={themePalette}
              onChange={(event) => {
                const next = event.target.value === 'neutral' ? 'neutral' : 'aqua';
                onThemePaletteChange(next);
              }}
            >
              <option value="aqua">2027 Aqua Splash</option>
              <option value="neutral">Neutral / High Contrast</option>
            </select>
          </div>

          <div className="arch-editor-row">
            <label className="arch-editor-label" htmlFor="arch-settings-color-scheme-select">
              Appearance
            </label>
            <select
              id="arch-settings-color-scheme-select"
              className="arch-editor-select"
              value={colorScheme}
              onChange={(event) => {
                const raw = event.target.value;
                const next: ColorScheme = raw === 'dark' || raw === 'light' ? raw : 'system';
                onColorSchemeChange(next);
              }}
            >
              <option value="system">System</option>
              <option value="dark">Dark</option>
              <option value="light">Light</option>
            </select>
          </div>

          <div className="arch-editor-row">
            <label className="arch-editor-label" htmlFor="arch-settings-editor-select">
              Editor
            </label>
            <select
              ref={selectRef}
              id="arch-settings-editor-select"
              className="arch-editor-select"
              value={selectValue}
              onChange={(event) => {
                const next = event.target.value;
                if (next === 'custom') {
                  onEditorCommandChange(isPreset ? 'nvim +{line} {file}' : editorCommand);
                } else {
                  onEditorCommandChange(next);
                }
              }}
            >
              {EDITOR_OPTIONS.map((option) => (
                <option key={option.id} value={option.id}>
                  {option.label}
                </option>
              ))}
              <option value="custom">Custom command…</option>
            </select>
            {selectValue === 'custom' && (
              <input
                type="text"
                className="arch-editor-custom-input"
                aria-label="Custom editor command or template"
                placeholder="nvim +{line} {file}"
                spellCheck={false}
                autoComplete="off"
                value={editorCommand}
                onChange={(event) => onEditorCommandChange(event.target.value)}
              />
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
