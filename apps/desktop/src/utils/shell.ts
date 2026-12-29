export type EditorPreset = 'code' | 'cursor' | 'phpstorm' | 'zed';

export type ShellFlavor = 'posix' | 'cmd' | 'powershell';

interface NavigatorWithUAData extends Navigator {
  userAgentData?: {
    platform?: string;
  };
}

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

/**
 * Detects the default shell flavor for the current runtime.
 * Returns `'cmd'` on Windows and `'posix'` everywhere else (including non-browser environments).
 */
export function detectShellFlavor(): ShellFlavor {
  if (typeof navigator === 'undefined') {
    return 'posix';
  }

  const nav = navigator as NavigatorWithUAData;
  const platform = nav.userAgentData?.platform ?? nav.platform ?? '';
  if (platform) {
    return platform.toLowerCase().startsWith('win') ? 'cmd' : 'posix';
  }

  const userAgent = nav.userAgent ?? '';
  return /\bwindows\b/i.test(userAgent) ? 'cmd' : 'posix';
}

/** Quotes an argument safely for POSIX shells using single quotes. */
export function quotePosixShellArg(value: string): string {
  return `'${value.replace(/'/g, "'\\''")}'`;
}

/**
 * Quotes an argument for Windows `cmd.exe` using double quotes.
 * Escapes embedded quotes as `""` and neutralizes `%`, `^`, and `!` expansion characters.
 */
export function quoteCmdArg(value: string): string {
  const escaped = value
    .replace(/"/g, '""')
    .replace(/%/g, '%%')
    .replace(/\^/g, '^^')
    .replace(/!/g, '^!');
  return `"${escaped}"`;
}

/** Quotes an argument safely for PowerShell using single quotes with doubled embedded quotes. */
export function quotePowerShellArg(value: string): string {
  return `'${value.replace(/'/g, "''")}'`;
}

/** Quotes an argument for the given shell flavor, defaulting to the detected platform shell. */
export function quoteShellArg(
  value: string,
  shell: ShellFlavor = detectShellFlavor(),
): string {
  switch (shell) {
    case 'cmd':
      return quoteCmdArg(value);
    case 'powershell':
      return quotePowerShellArg(value);
    case 'posix':
    default:
      return quotePosixShellArg(value);
  }
}

/**
 * Builds a copyable, shell-quoted command to open a file (and optional line) in the chosen editor.
 * Defaults to the detected platform shell flavor (`'cmd'` on Windows, `'posix'` otherwise).
 */
export function buildEditorOpenCommand(
  absPath: string,
  line: number | null,
  editor: string = 'code',
  shell: ShellFlavor = detectShellFlavor(),
): string {
  const hasLine = line !== null && line > 0;
  const target = hasLine ? `${absPath}:${line}` : absPath;
  const trimmed = editor.trim() || 'code';
  const quote = (value: string): string => quoteShellArg(value, shell);

  switch (trimmed) {
    case 'code':
    case 'cursor':
      return `${trimmed} -g ${quote(target)}`;
    case 'phpstorm':
      return hasLine
        ? `phpstorm --line ${line} ${quote(absPath)}`
        : `phpstorm ${quote(absPath)}`;
    case 'zed':
      return `zed ${quote(target)}`;
    default: {
      if (trimmed.includes('{target}') || trimmed.includes('{file}') || trimmed.includes('{line}')) {
        return trimmed
          .replace(/\{target\}/g, () => quote(target))
          .replace(/\{file\}/g, () => quote(absPath))
          .replace(/\{line\}/g, hasLine ? String(line) : '1');
      }
      return `${quote(trimmed)} ${quote(target)}`;
    }
  }
}
