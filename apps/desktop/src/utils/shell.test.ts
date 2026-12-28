import { describe, expect, it } from 'vitest';
import { buildEditorOpenCommand, quotePosixShellArg } from './shell';

describe('quotePosixShellArg', () => {
  it('wraps simple paths in single quotes', () => {
    expect(quotePosixShellArg('app/Actions/Pay.php')).toBe("'app/Actions/Pay.php'");
  });

  it('escapes embedded single quotes safely', () => {
    expect(quotePosixShellArg("it's/file.php")).toBe("'it'\\''s/file.php'");
  });

  it('preserves shell metacharacters literally inside single quotes', () => {
    expect(quotePosixShellArg('$(rm -rf /); `id`')).toBe("'$(rm -rf /); `id`'");
  });
});

describe('buildEditorOpenCommand', () => {
  it('includes line number when positive', () => {
    expect(buildEditorOpenCommand('/repo/app/My File.php', 42)).toBe(
      "code -g '/repo/app/My File.php:42'",
    );
  });

  it('omits line number when null or non-positive', () => {
    expect(buildEditorOpenCommand('/repo/app/Pay.php', null)).toBe("code -g '/repo/app/Pay.php'");
    expect(buildEditorOpenCommand('/repo/app/Pay.php', 0)).toBe("code -g '/repo/app/Pay.php'");
  });
});
