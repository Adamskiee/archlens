import { useState } from 'react';

export interface RemovedFilesBarProps {
  baseRef: string;
  removedFiles: string[];
}

/** Collapsible bar listing files removed relative to the active Git diff base ref. */
export function RemovedFilesBar({ baseRef, removedFiles }: RemovedFilesBarProps) {
  const [expanded, setExpanded] = useState(false);

  if (removedFiles.length === 0) {
    return null;
  }

  return (
    <div className="arch-removed-bar" aria-label="Removed files in Git diff">
      <button
        type="button"
        className="arch-removed-toggle"
        aria-expanded={expanded}
        onClick={() => setExpanded((prev) => !prev)}
      >
        <span className="arch-pill arch-pill--diag-error">{`−${removedFiles.length} removed`}</span>
        <span className="arch-removed-label">
          {`${removedFiles.length === 1 ? '1 removed file' : `${removedFiles.length} removed files`} vs ${baseRef}`}
        </span>
        <span className="arch-removed-chevron">{expanded ? 'Hide' : 'Show'}</span>
      </button>

      {expanded && (
        <ul className="arch-removed-list">
          {removedFiles.map((file) => (
            <li key={file} className="arch-removed-item" title={file}>
              {file}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
