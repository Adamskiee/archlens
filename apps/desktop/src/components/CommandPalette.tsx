import { useEffect, useMemo, useRef, useState } from 'react';
import { IconSearch } from './Icons';

export interface CommandPaletteItem {
  id: string;
  label: string;
  category: string;
  shortcut?: string;
  disabled?: boolean;
  disabledReason?: string;
  onSelect: () => void;
}

export interface CommandPaletteProps {
  open: boolean;
  commands: readonly CommandPaletteItem[];
  onClose: () => void;
}

/** Accessible VS Code-style Command Palette / Quick Pick dialog. */
export function CommandPalette({ open, commands, onClose }: CommandPaletteProps) {
  const [query, setQuery] = useState('');
  const [activeIndex, setActiveIndex] = useState(0);
  const [keyboardNav, setKeyboardNav] = useState(false);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const optionRefs = useRef<Array<HTMLLIElement | null>>([]);
  const navViaKeyboardRef = useRef(false);
  const lastPointerPosRef = useRef<{ x: number; y: number } | null>(null);

  useEffect(() => {
    if (!open) {
      return;
    }
    setQuery('');
    setActiveIndex(0);
    setKeyboardNav(false);
    navViaKeyboardRef.current = false;
    lastPointerPosRef.current = null;
    inputRef.current?.focus();
  }, [open]);

  const filtered = useMemo(() => {
    const trimmed = query.trim().toLowerCase();
    if (!trimmed) {
      return commands;
    }
    return commands.filter((cmd) => {
      const haystack = `${cmd.category} ${cmd.label}`.toLowerCase();
      return haystack.includes(trimmed);
    });
  }, [commands, query]);

  useEffect(() => {
    if (activeIndex >= filtered.length) {
      setActiveIndex(Math.max(0, filtered.length - 1));
    }
  }, [activeIndex, filtered.length]);

  useEffect(() => {
    if (!open || !navViaKeyboardRef.current) {
      return;
    }
    optionRefs.current[activeIndex]?.scrollIntoView?.({ block: 'nearest' });
  }, [activeIndex, filtered.length, open]);

  if (!open) {
    return null;
  }

  const executeItem = (item: CommandPaletteItem | undefined) => {
    if (!item || item.disabled) {
      return;
    }
    item.onSelect();
    onClose();
  };

  const handleKeyDown = (event: React.KeyboardEvent<HTMLElement>) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onClose();
      return;
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      event.stopPropagation();
      if (filtered.length > 0) {
        navViaKeyboardRef.current = true;
        setKeyboardNav(true);
        setActiveIndex((prev) => (prev + 1) % filtered.length);
      }
      return;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      event.stopPropagation();
      if (filtered.length > 0) {
        navViaKeyboardRef.current = true;
        setKeyboardNav(true);
        setActiveIndex((prev) => (prev - 1 + filtered.length) % filtered.length);
      }
      return;
    }
    if (event.key === 'Home') {
      event.preventDefault();
      event.stopPropagation();
      if (filtered.length > 0) {
        navViaKeyboardRef.current = true;
        setKeyboardNav(true);
        setActiveIndex(0);
      }
      return;
    }
    if (event.key === 'End') {
      event.preventDefault();
      event.stopPropagation();
      if (filtered.length > 0) {
        navViaKeyboardRef.current = true;
        setKeyboardNav(true);
        setActiveIndex(filtered.length - 1);
      }
      return;
    }
    if (event.key === 'Enter') {
      event.preventDefault();
      event.stopPropagation();
      executeItem(filtered[activeIndex]);
    }
  };

  const handlePointerMove = (event: React.MouseEvent<HTMLDivElement>) => {
    const prev = lastPointerPosRef.current;
    if (!prev) {
      lastPointerPosRef.current = { x: event.clientX, y: event.clientY };
      return;
    }
    const movedEnough =
      Math.abs(event.clientX - prev.x) > 2 || Math.abs(event.clientY - prev.y) > 2;
    if (!movedEnough) {
      return;
    }
    lastPointerPosRef.current = { x: event.clientX, y: event.clientY };
    if (keyboardNav) {
      setKeyboardNav(false);
    }
  };

  const activeItem = filtered[activeIndex];
  const activeOptionId = activeItem ? `arch-command-option-${activeItem.id}` : undefined;

  return (
    <div
      className="arch-command-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) {
          onClose();
        }
      }}
    >
      <div
        className="arch-command-palette"
        role="dialog"
        aria-modal="true"
        aria-label="Command Palette"
        onKeyDown={handleKeyDown}
        onMouseMove={handlePointerMove}
      >
        <div className="arch-command-input-wrap">
          <IconSearch size={15} className="arch-command-search-icon" />
          <input
            ref={inputRef}
            type="text"
            className="arch-command-input"
            placeholder="Type a command…"
            aria-label="Filter commands"
            aria-controls="arch-command-listbox"
            aria-activedescendant={activeOptionId}
            spellCheck={false}
            autoComplete="off"
            value={query}
            onChange={(event) => {
              navViaKeyboardRef.current = true;
              setKeyboardNav(true);
              setQuery(event.target.value);
              setActiveIndex(0);
            }}
          />
        </div>

        <ul
          id="arch-command-listbox"
          className={
            keyboardNav
              ? 'arch-command-list arch-command-list--keyboard-nav'
              : 'arch-command-list'
          }
          role="listbox"
          aria-label="Commands"
        >
          {filtered.length === 0 ? (
            <li className="arch-command-empty">No matching commands</li>
          ) : (
            filtered.map((cmd, index) => {
              const isActive = index === activeIndex;
              return (
                <li
                  key={cmd.id}
                  id={`arch-command-option-${cmd.id}`}
                  ref={(el) => {
                    optionRefs.current[index] = el;
                  }}
                  role="option"
                  aria-selected={isActive}
                  aria-disabled={cmd.disabled ? 'true' : undefined}
                  title={cmd.disabled ? cmd.disabledReason : cmd.label}
                  className={[
                    'arch-command-item',
                    isActive ? 'arch-command-item--active' : '',
                    cmd.disabled ? 'arch-command-item--disabled' : '',
                  ]
                    .filter(Boolean)
                    .join(' ')}
                  onMouseMove={() => {
                    if (!keyboardNav && activeIndex !== index) {
                      navViaKeyboardRef.current = false;
                      setActiveIndex(index);
                    }
                  }}
                  onClick={() => executeItem(cmd)}
                >
                  <div className="arch-command-item-main">
                    <span className="arch-command-category">{cmd.category}</span>
                    <span className="arch-command-label">{cmd.label}</span>
                    {cmd.disabled && cmd.disabledReason && (
                      <span className="arch-command-reason">{cmd.disabledReason}</span>
                    )}
                  </div>
                  {cmd.shortcut && (
                    <kbd className="arch-kbd arch-command-kbd">{cmd.shortcut}</kbd>
                  )}
                </li>
              );
            })
          )}
        </ul>
      </div>
    </div>
  );
}
