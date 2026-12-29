export type EditorPreset = 'code' | 'cursor' | 'phpstorm' | 'zed';

export interface EditorOption {
  id: EditorPreset;
  label: string;
}

export const EDITOR_OPTIONS: readonly EditorOption[] = [
  { id: 'code', label: 'VS Code (code)' },
  { id: 'cursor', label: 'Cursor (cursor)' },
  { id: 'phpstorm', label: 'PhpStorm (phpstorm)' },
  { id: 'zed', label: 'Zed (zed)' },
] as const;

/** Quotes an argument safely for POSIX shells using single quotes. */
export function quotePosixShellArg(value: string): string {
  return `'${value.replace(/'/g, "'\\''")}'`;
}

/** Builds a copyable, POSIX shell-quoted command to open a file (and optional line) in the chosen editor. */
export function buildEditorOpenCommand(
  absPath: string,
  line: number | null,
  editor: string = 'code',
): string {
  const hasLine = line !== null && line > 0;
  const target = hasLine ? `${absPath}:${line}` : absPath;
  const trimmed = editor.trim() || 'code';

  switch (trimmed) {
    case 'code':
    case 'cursor':
      return `${trimmed} -g ${quotePosixShellArg(target)}`;
    case 'phpstorm':
      return hasLine
        ? `phpstorm --line ${line} ${quotePosixShellArg(absPath)}`
        : `phpstorm ${quotePosixShellArg(absPath)}`;
    case 'zed':
      return `zed ${quotePosixShellArg(target)}`;
    default: {
      if (trimmed.includes('{target}') || trimmed.includes('{file}') || trimmed.includes('{line}')) {
        return trimmed
          .replace(/\{target\}/g, quotePosixShellArg(target))
          .replace(/\{file\}/g, quotePosixShellArg(absPath))
          .replace(/\{line\}/g, hasLine ? String(line) : '1');
      }
      return `${quotePosixShellArg(trimmed)} ${quotePosixShellArg(target)}`;
    }
  }
}
