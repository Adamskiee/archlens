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
  it('includes line number when positive for default code preset', () => {
    expect(buildEditorOpenCommand('/repo/app/My File.php', 42)).toBe(
      "code -g '/repo/app/My File.php:42'",
    );
  });

  it('omits line number when null or non-positive', () => {
    expect(buildEditorOpenCommand('/repo/app/Pay.php', null)).toBe("code -g '/repo/app/Pay.php'");
    expect(buildEditorOpenCommand('/repo/app/Pay.php', 0)).toBe("code -g '/repo/app/Pay.php'");
  });

  it('supports cursor, phpstorm, and zed presets', () => {
    expect(buildEditorOpenCommand('/repo/app/My File.php', 12, 'cursor')).toBe(
      "cursor -g '/repo/app/My File.php:12'",
    );
    expect(buildEditorOpenCommand('/repo/app/My File.php', 12, 'phpstorm')).toBe(
      "phpstorm --line 12 '/repo/app/My File.php'",
    );
    expect(buildEditorOpenCommand('/repo/app/My File.php', null, 'phpstorm')).toBe(
      "phpstorm '/repo/app/My File.php'",
    );
    expect(buildEditorOpenCommand('/repo/app/My File.php', 12, 'zed')).toBe(
      "zed '/repo/app/My File.php:12'",
    );
  });

  it('quotes custom editor commands and targets safely', () => {
    expect(buildEditorOpenCommand('/repo/app/Pay.php', 7, '/opt/my editor/bin')).toBe(
      "'/opt/my editor/bin' '/repo/app/Pay.php:7'",
    );
    expect(buildEditorOpenCommand("/repo/it's.php", 10, 'nvim +{line} {file}')).toBe(
      "nvim +10 '/repo/it'\\''s.php'",
    );
    expect(buildEditorOpenCommand('/repo/app/Pay.php', null, 'mytool {target}')).toBe(
      "mytool '/repo/app/Pay.php'",
    );
  });
});
