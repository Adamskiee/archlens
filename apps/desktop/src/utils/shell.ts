/** Quotes an argument safely for POSIX shells using single quotes. */
export function quotePosixShellArg(value: string): string {
  return `'${value.replace(/'/g, "'\\''")}'`;
}

/** Builds a copyable, shell-quoted VS Code open command for a file and optional line number. */
export function buildEditorOpenCommand(absPath: string, line: number | null): string {
  const target = line !== null && line > 0 ? `${absPath}:${line}` : absPath;
  return `code -g ${quotePosixShellArg(target)}`;
}
