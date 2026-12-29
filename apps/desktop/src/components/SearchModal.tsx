import { useEffect, useRef, useState, type RefObject } from 'react';
import { searchNodes, type SearchNodeResult } from '../api/tauri';

export interface SearchModalProps {
  open: boolean;
  onClose: () => void;
  onSelect: (result: SearchNodeResult) => void;
  searchFn?: (query: string, limit?: number) => Promise<SearchNodeResult[]>;
  triggerRef?: RefObject<HTMLElement | null>;
}

const DEFAULT_LIMIT = 50;
const SEARCH_DEBOUNCE_MS = 150;
const FOCUSABLE_SELECTOR =
  'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])';

/** Modal command palette for searching all graph nodes, including collapsed clusters. */
export function SearchModal({
  open,
  onClose,
  onSelect,
  searchFn = searchNodes,
  triggerRef,
}: SearchModalProps) {
  const [query, setQuery] = useState('');
  const [results, setResults] = useState<SearchNodeResult[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [activeIndex, setActiveIndex] = useState(0);

  const modalRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const optionRefs = useRef<Array<HTMLLIElement | null>>([]);
  const previousFocusRef = useRef<HTMLElement | null>(null);
  const requestIdRef = useRef(0);

  useEffect(() => {
    if (!open) {
      return;
    }
    previousFocusRef.current =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;
    setQuery('');
    setActiveIndex(0);
    setError(null);
    const frameId = requestAnimationFrame(() => {
      inputRef.current?.focus();
    });
    return () => {
      cancelAnimationFrame(frameId);
      const restoreTarget = triggerRef?.current ?? previousFocusRef.current;
      restoreTarget?.focus();
    };
  }, [open, triggerRef]);

  useEffect(() => {
    if (!open || results.length === 0) {
      return;
    }
    optionRefs.current[activeIndex]?.scrollIntoView?.({ block: 'nearest' });
  }, [open, activeIndex, results.length]);

  useEffect(() => {
    if (!open) {
      return;
    }

    const runSearch = () => {
      const requestId = ++requestIdRef.current;
      setLoading(true);
      setError(null);
      void searchFn(query, DEFAULT_LIMIT)
        .then((matches) => {
          if (requestId !== requestIdRef.current) {
            return;
          }
          setResults(matches);
          setActiveIndex(0);
        })
        .catch((err) => {
          if (requestId !== requestIdRef.current) {
            return;
          }
          setResults([]);
          setError(err instanceof Error ? err.message : String(err));
        })
        .finally(() => {
          if (requestId === requestIdRef.current) {
            setLoading(false);
          }
        });
    };

    if (query.length === 0) {
      runSearch();
      return;
    }

    const timerId = setTimeout(runSearch, SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(timerId);
  }, [open, query, searchFn]);

  if (!open) {
    return null;
  }

  const handleSelectResult = (result: SearchNodeResult) => {
    onSelect(result);
    onClose();
  };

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
      return;
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      setActiveIndex((current) =>
        results.length === 0 ? 0 : Math.min(current + 1, results.length - 1),
      );
      return;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      setActiveIndex((current) => (results.length === 0 ? 0 : Math.max(current - 1, 0)));
      return;
    }
    if (event.key === 'Enter' && results[activeIndex]) {
      event.preventDefault();
      handleSelectResult(results[activeIndex]);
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
        className="arch-search-modal"
        role="dialog"
        aria-modal="true"
        aria-label="Search architecture nodes"
        onClick={(event) => event.stopPropagation()}
      >
        <div className="arch-search-input-row">
          <input
            ref={inputRef}
            type="search"
            className="arch-search-input"
            role="combobox"
            aria-autocomplete="list"
            aria-controls="arch-search-listbox"
            aria-expanded={results.length > 0}
            aria-activedescendant={
              results[activeIndex] ? `arch-search-option-${activeIndex}` : undefined
            }
            aria-label="Search nodes by label, id, layer, or file"
            placeholder="Search all nodes (including collapsed)…"
            spellCheck={false}
            autoComplete="off"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
          <button
            type="button"
            className="arch-btn arch-search-close"
            onClick={onClose}
            aria-label="Close search"
          >
            Esc
          </button>
        </div>

        <div className="arch-search-body">
          {loading && <p className="arch-search-status" aria-live="polite">Searching…</p>}
          {error && (
            <p className="arch-search-error" role="alert">
              {error}
            </p>
          )}
          {!loading && !error && results.length === 0 && (
            <p className="arch-search-status" aria-live="polite">No matching nodes found.</p>
          )}
          {!error && results.length > 0 && (
            <ul id="arch-search-listbox" className="arch-search-list" role="listbox" aria-label="Search results">
              {results.map((result, index) => {
                const fileHint = result.file
                  ? `${result.file}${result.line !== null ? `:${result.line}` : ''}`
                  : result.id;
                const isActive = index === activeIndex;

                return (
                  <li
                    key={result.id}
                    id={`arch-search-option-${index}`}
                    ref={(el) => {
                      optionRefs.current[index] = el;
                    }}
                    role="option"
                    aria-selected={isActive}
                    className={
                      isActive
                        ? 'arch-search-item arch-search-item--active'
                        : 'arch-search-item'
                    }
                    onMouseEnter={() => setActiveIndex(index)}
                    onClick={() => handleSelectResult(result)}
                  >
                    <div className="arch-search-item-main">
                      <span className="arch-badge arch-badge--layer">{result.layer}</span>
                      <span className="arch-search-item-label">{result.label}</span>
                      <span className="arch-pill arch-pill--muted">{result.parent_cluster_id}</span>
                    </div>
                    <span className="arch-search-item-file" title={fileHint}>
                      {fileHint}
                    </span>
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      </div>
    </div>
  );
}
