import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  buildEditorOpenCommand,
  detectShellFlavor,
  quoteCmdArg,
  quotePosixShellArg,
  quotePowerShellArg,
  quoteShellArg,
} from './shell';

describe('detectShellFlavor', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('returns posix when navigator is undefined', () => {
    vi.stubGlobal('navigator', undefined);
    expect(detectShellFlavor()).toBe('posix');
  });

  it('detects Windows from userAgentData.platform', () => {
    vi.stubGlobal('navigator', {
      userAgentData: { platform: 'Windows' },
      platform: 'Linux x86_64',
      userAgent: 'Mozilla/5.0 (X11; Linux x86_64)',
    });
    expect(detectShellFlavor()).toBe('cmd');
  });

  it('detects non-Windows from userAgentData.platform', () => {
    vi.stubGlobal('navigator', {
      userAgentData: { platform: 'macOS' },
      platform: 'MacIntel',
      userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X)',
    });
    expect(detectShellFlavor()).toBe('posix');
  });

  it('falls back to navigator.platform when userAgentData is absent', () => {
    vi.stubGlobal('navigator', { platform: 'Win32', userAgent: '' });
    expect(detectShellFlavor()).toBe('cmd');

    vi.stubGlobal('navigator', { platform: 'Linux x86_64', userAgent: '' });
    expect(detectShellFlavor()).toBe('posix');
  });

  it('falls back to navigator.userAgent when platform strings are absent', () => {
    vi.stubGlobal('navigator', {
      platform: '',
      userAgent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)',
    });
    expect(detectShellFlavor()).toBe('cmd');

    vi.stubGlobal('navigator', {
      platform: '',
      userAgent: 'Mozilla/5.0 (X11; Linux x86_64)',
    });
    expect(detectShellFlavor()).toBe('posix');
  });
});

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

describe('quoteCmdArg', () => {
  it('wraps simple and spaced Windows paths in double quotes', () => {
    expect(quoteCmdArg('C:\\repo\\app\\Pay.php')).toBe('"C:\\repo\\app\\Pay.php"');
    expect(quoteCmdArg('C:\\My Repo\\app\\My File.php')).toBe('"C:\\My Repo\\app\\My File.php"');
  });

  it('escapes embedded double quotes as doubled quotes', () => {
    expect(quoteCmdArg('C:\\repo\\say "hi".php')).toBe('"C:\\repo\\say ""hi"".php"');
  });

  it('neutralizes cmd.exe expansion metacharacters', () => {
    expect(quoteCmdArg('C:\\repo\\%PATH%^!VAR!.php')).toBe('"C:\\repo\\%%PATH%%^^^!VAR^!.php"');
  });
});

describe('quotePowerShellArg', () => {
  it('wraps paths in single quotes', () => {
    expect(quotePowerShellArg('C:\\My Repo\\app\\My File.php')).toBe(
      "'C:\\My Repo\\app\\My File.php'",
    );
  });

  it('escapes embedded single quotes by doubling them', () => {
    expect(quotePowerShellArg("C:\\repo\\it's.php")).toBe("'C:\\repo\\it''s.php'");
  });

  it('preserves PowerShell metacharacters literally inside single quotes', () => {
    expect(quotePowerShellArg('C:\\repo\\$(Get-Date).php')).toBe("'C:\\repo\\$(Get-Date).php'");
  });
});

describe('quoteShellArg', () => {
  it('dispatches to the requested shell flavor', () => {
    expect(quoteShellArg("it's \"here\" %1", 'posix')).toBe("'it'\\''s \"here\" %1'");
    expect(quoteShellArg("it's \"here\" %1", 'cmd')).toBe('"it\'s ""here"" %%1"');
    expect(quoteShellArg("it's \"here\" %1", 'powershell')).toBe("'it''s \"here\" %1'");
  });
});

describe('buildEditorOpenCommand', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('includes line number when positive for default code preset', () => {
    expect(buildEditorOpenCommand('/repo/app/My File.php', 42, 'code', 'posix')).toBe(
      "code -g '/repo/app/My File.php:42'",
    );
  });

  it('omits line number when null or non-positive', () => {
    expect(buildEditorOpenCommand('/repo/app/Pay.php', null, 'code', 'posix')).toBe(
      "code -g '/repo/app/Pay.php'",
    );
    expect(buildEditorOpenCommand('/repo/app/Pay.php', 0, 'code', 'posix')).toBe(
      "code -g '/repo/app/Pay.php'",
    );
  });

  it('supports cursor, phpstorm, and zed presets on POSIX', () => {
    expect(buildEditorOpenCommand('/repo/app/My File.php', 12, 'cursor', 'posix')).toBe(
      "cursor -g '/repo/app/My File.php:12'",
    );
    expect(buildEditorOpenCommand('/repo/app/My File.php', 12, 'phpstorm', 'posix')).toBe(
      "phpstorm --line 12 '/repo/app/My File.php'",
    );
    expect(buildEditorOpenCommand('/repo/app/My File.php', null, 'phpstorm', 'posix')).toBe(
      "phpstorm '/repo/app/My File.php'",
    );
    expect(buildEditorOpenCommand('/repo/app/My File.php', 12, 'zed', 'posix')).toBe(
      "zed '/repo/app/My File.php:12'",
    );
  });

  it('supports all presets on Windows cmd.exe', () => {
    const winPath = 'C:\\My Repo\\app\\My File.php';
    expect(buildEditorOpenCommand(winPath, 42, 'code', 'cmd')).toBe(
      'code -g "C:\\My Repo\\app\\My File.php:42"',
    );
    expect(buildEditorOpenCommand(winPath, 12, 'cursor', 'cmd')).toBe(
      'cursor -g "C:\\My Repo\\app\\My File.php:12"',
    );
    expect(buildEditorOpenCommand(winPath, 12, 'phpstorm', 'cmd')).toBe(
      'phpstorm --line 12 "C:\\My Repo\\app\\My File.php"',
    );
    expect(buildEditorOpenCommand(winPath, null, 'phpstorm', 'cmd')).toBe(
      'phpstorm "C:\\My Repo\\app\\My File.php"',
    );
    expect(buildEditorOpenCommand(winPath, 12, 'zed', 'cmd')).toBe(
      'zed "C:\\My Repo\\app\\My File.php:12"',
    );
  });

  it('supports PowerShell quoting for presets and embedded quotes', () => {
    expect(buildEditorOpenCommand("C:\\My Repo\\it's.php", 9, 'code', 'powershell')).toBe(
      "code -g 'C:\\My Repo\\it''s.php:9'",
    );
    expect(buildEditorOpenCommand("C:\\My Repo\\it's.php", null, 'zed', 'powershell')).toBe(
      "zed 'C:\\My Repo\\it''s.php'",
    );
  });

  it('quotes custom editor commands and targets safely across shells', () => {
    expect(buildEditorOpenCommand('/repo/app/Pay.php', 7, '/opt/my editor/bin', 'posix')).toBe(
      "'/opt/my editor/bin' '/repo/app/Pay.php:7'",
    );
    expect(buildEditorOpenCommand("/repo/it's.php", 10, 'nvim +{line} {file}', 'posix')).toBe(
      "nvim +10 '/repo/it'\\''s.php'",
    );
    expect(buildEditorOpenCommand('/repo/app/Pay.php', null, 'mytool {target}', 'posix')).toBe(
      "mytool '/repo/app/Pay.php'",
    );

    expect(
      buildEditorOpenCommand('C:\\repo\\a "b".php', 7, 'C:\\Program Files\\My Editor\\ed.exe', 'cmd'),
    ).toBe('"C:\\Program Files\\My Editor\\ed.exe" "C:\\repo\\a ""b"".php:7"');
    expect(
      buildEditorOpenCommand('C:\\repo\\it%1.php', 10, 'nvim +{line} {file}', 'cmd'),
    ).toBe('nvim +10 "C:\\repo\\it%%1.php"');
    expect(
      buildEditorOpenCommand("C:\\repo\\it's.php", null, 'mytool {target}', 'powershell'),
    ).toBe("mytool 'C:\\repo\\it''s.php'");
  });

  it('uses detected shell flavor when shell argument is omitted', () => {
    vi.stubGlobal('navigator', { platform: 'Win32', userAgent: '' });
    expect(buildEditorOpenCommand('C:\\My Repo\\Pay.php', 5)).toBe(
      'code -g "C:\\My Repo\\Pay.php:5"',
    );

    vi.stubGlobal('navigator', { platform: 'MacIntel', userAgent: '' });
    expect(buildEditorOpenCommand('/repo/My File.php', 5)).toBe(
      "code -g '/repo/My File.php:5'",
    );
  });
});
