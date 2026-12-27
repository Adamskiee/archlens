#!/usr/bin/env php
<?php

declare(strict_types=1);

/**
 * ArchLens PHP reference runner for Laravel projects.
 *
 * SECURITY WARNING: Scanning executes target project PHP code by loading
 * `vendor/autoload.php` and bootstrapping `bootstrap/app.php`. Only run
 * scanning commands on trusted repositories. Passing `--no-scan` when a
 * cached `graph.json` exists skips loading target project code.
 */

use ArchLens\Adapters\Laravel\LaravelScanner;
use ArchLens\Core\ArchitectureGraph;
use ArchLens\Core\DiffRenderer;
use ArchLens\Core\DotRenderer;
use ArchLens\Core\GraphDiff;
use ArchLens\Core\TerminalTreeRenderer;
use Illuminate\Contracts\Console\Kernel;
use Illuminate\Routing\Router;
use Symfony\Component\Process\Process;

$toolRoot = dirname(__DIR__);

spl_autoload_register(static function (string $class) use ($toolRoot): void {
    $prefix = 'ArchLens\\';
    if (! str_starts_with($class, $prefix)) {
        return;
    }

    $relative = str_replace('\\', '/', substr($class, strlen($prefix)));
    $file = $toolRoot.'/src/'.$relative.'.php';
    if (is_file($file)) {
        require_once $file;
    }
});

$toolAutoload = $toolRoot.'/vendor/autoload.php';
if (is_file($toolAutoload)) {
    require_once $toolAutoload;
}

/**
 * @param  list<string>  $argv
 * @return array{command: string, positionals: list<string>, options: array<string, string|bool>}
 */
function parseCliArgs(array $argv): array
{
    $args = array_slice($argv, 1);
    $command = 'help';
    $positionals = [];
    $options = [];

    foreach ($args as $arg) {
        if (str_starts_with($arg, '--')) {
            $trimmed = substr($arg, 2);
            if (str_contains($trimmed, '=')) {
                [$k, $v] = explode('=', $trimmed, 2);
                $options[$k] = $v;
            } else {
                $options[$trimmed] = true;
            }
        } elseif ($command === 'help') {
            $command = $arg;
        } else {
            $positionals[] = $arg;
        }
    }

    return ['command' => $command, 'positionals' => $positionals, 'options' => $options];
}

function resolveProjectRoot(?string $projectOption): string
{
    $candidate = $projectOption !== null && $projectOption !== '' ? $projectOption : (getcwd() ?: '.');
    $real = realpath($candidate);
    if ($real === false || ! is_dir($real)) {
        fwrite(STDERR, "Error: Project directory not found: {$candidate}\n");
        exit(1);
    }

    // Walk up if invoked from inside a subdirectory of a Laravel project
    $current = $real;
    while (true) {
        if (is_file($current.'/artisan') && is_file($current.'/bootstrap/app.php')) {
            return $current;
        }

        $parent = dirname($current);
        if ($parent === $current) {
            break;
        }
        $current = $parent;
    }

    fwrite(STDERR, "Error: Could not locate a Laravel project (artisan + bootstrap/app.php) starting from: {$real}\n");
    exit(1);
}

function resolveOutputRoot(string $projectRoot, ?string $outOption): string
{
    if ($outOption !== null && $outOption !== '') {
        return rtrim($outOption, '/');
    }

    $home = getenv('HOME') ?: sys_get_temp_dir();
    $cacheBase = getenv('XDG_CACHE_HOME') ?: $home.'/.cache';
    $slug = preg_replace('/[^a-zA-Z0-9._-]+/', '-', basename($projectRoot)) ?: 'laravel';
    $hash = substr(sha1($projectRoot), 0, 8);

    return rtrim($cacheBase, '/')."/archlens/{$slug}-{$hash}";
}

function printSummaryTable(string $title, array $counts): void
{
    if ($counts === []) {
        return;
    }

    echo $title."\n";
    echo str_repeat('─', 34)."\n";
    foreach ($counts as $key => $count) {
        printf("  %-22s %6d\n", $key, $count);
    }
    echo "\n";
}

function detectPrimaryWorktree(string $headRoot): ?string
{
    $process = new Process(['git', 'worktree', 'list', '--porcelain'], $headRoot);
    $process->run();
    if (! $process->isSuccessful()) {
        return null;
    }

    $realHead = realpath($headRoot) ?: $headRoot;
    foreach (preg_split('/\R/', $process->getOutput()) ?: [] as $line) {
        if (str_starts_with($line, 'worktree ')) {
            $candidate = trim(substr($line, strlen('worktree ')));
            $realCandidate = realpath($candidate) ?: $candidate;
            if ($realCandidate !== '' && $realCandidate !== $realHead && is_dir($realCandidate)) {
                return $realCandidate;
            }
            // The first entry is the primary worktree; if it matches head, we are not in a linked worktree.
            return null;
        }
    }

    return null;
}

function scanProjectAt(string $projectRoot, string $toolRoot, string $reportsDir, bool $noScan): ArchitectureGraph
{
    $reportPath = $reportsDir.'/graph.json';
    if ($noScan && is_file($reportPath)) {
        return ArchitectureGraph::loadJson($reportPath);
    }

    $autoloadPath = $projectRoot.'/vendor/autoload.php';
    if (! is_file($autoloadPath)) {
        fwrite(STDERR, "Error: {$autoloadPath} not found. Run `composer install` in {$projectRoot} or pass --base=<graph.json>.\n");
        exit(1);
    }

    require_once $autoloadPath;

    if (! class_exists(\PhpParser\ParserFactory::class) || ! method_exists(\PhpParser\ParserFactory::class, 'createForNewestSupportedVersion')) {
        fwrite(STDERR, "Error: nikic/php-parser ^5.0 is required. Run `composer install` in {$toolRoot} or in {$projectRoot}.\n");
        exit(1);
    }

    $app = require $projectRoot.'/bootstrap/app.php';
    /** @var Kernel $kernel */
    $kernel = $app->make(Kernel::class);
    $kernel->bootstrap();

    /** @var Router $router */
    $router = $app->make(Router::class);
    $scanner = new LaravelScanner($router, $projectRoot, $app->version());
    $graph = $scanner->scan();
    $scanner->writeReports($graph, $reportsDir);

    return $graph;
}

$parsed = parseCliArgs($argv);
$command = $parsed['command'];
$positionals = $parsed['positionals'];
$options = $parsed['options'];

if ($command === 'help' || isset($options['help'])) {
    echo <<<'TXT'
ArchLens — Framework-Aware Architecture & Dependency Explorer

Usage:
  archlens <command> [arguments] [options]

Commands:
  scan                       Scan AST, routes, and migrations into JSON reports
  map                        Generate complete architecture diagram (.dot, .svg, viewer)
  dependencies [target]      Generate dependency graph or print tree for a target
  feature <name>             Isolate a feature/domain into terminal tree + SVG diagram
  impact <target>            Show direct & indirect reverse dependents of a target
  context <target>           Print compact Markdown context packet for AI design review
  diff                       Compare architecture graphs across git worktrees or JSON reports
  watch                      Auto-rebuild on source changes + live-reload browser viewer
  view                       Start live viewer without file watching
  path                       Print the isolated output cache directory for this worktree

Common Options:
  --project=DIR              Target project or worktree (defaults to current dir)
  --out=DIR                  Override output directory (defaults to ~/.cache/archlens/<slug>)
  --no-scan                  Reuse cached graph.json instead of rescanning
  --dot-only                 Only write .dot file without invoking Graphviz dot
  --no-svg                   Alias for --dot-only on `diff`
  --base=DIR|GRAPH.JSON      Base worktree or graph.json for `diff` (auto-detects primary worktree)
  --head=DIR|GRAPH.JSON      Head worktree or graph.json for `diff` (defaults to current worktree)
  --format=text|markdown|json Output format for `diff` (default: text)
  --impact                   Include reverse-dependent impact analysis in `diff`
  --raw                      Include framework middleware/base Controller edges in diagrams
  --rankdir=LR|TB            Graphviz layout direction for `map` (default: LR)
  --depth=N                  Traversal depth for `feature` (3) or `impact`/`context`/`diff` (5)
  --quickfix                 Format `impact` output for Neovim quickfix (file:line:col:msg)
  --port=PORT                Viewer HTTP port for `watch`/`view` (default: 5179, auto-bumps if busy)
  --feature=NAME             Extra feature diagram(s) to keep rebuilt during `watch`
  --no-browser               Do not auto-open browser on `watch`/`view`

TXT;
    exit(0);
}

if ($command === 'diff') {
    try {
        $headArg = is_string($options['head'] ?? null) ? $options['head'] : (is_string($options['project'] ?? null) ? $options['project'] : null);
        $baseArg = is_string($options['base'] ?? null) ? $options['base'] : null;
        $format = strtolower(is_string($options['format'] ?? null) ? $options['format'] : 'text');
        $noScan = isset($options['no-scan']);
        $includeImpact = isset($options['impact']);
        $depth = max(1, (int) (is_string($options['depth'] ?? null) ? $options['depth'] : 5));
        $renderSvg = ! isset($options['dot-only']) && ! isset($options['no-svg']);

        if (! in_array($format, ['text', 'markdown', 'json'], true)) {
            fwrite(STDERR, "Error: Invalid --format='{$format}'. Expected text, markdown, or json.\n");
            exit(1);
        }

        if ($headArg !== null && is_file($headArg)) {
            $headGraph = ArchitectureGraph::loadJson($headArg);
            $headOutputRoot = resolveOutputRoot(dirname(realpath($headArg) ?: $headArg), is_string($options['out'] ?? null) ? $options['out'] : null);
            $headRoot = null;
        } else {
            $headRoot = resolveProjectRoot($headArg);
            $headOutputRoot = resolveOutputRoot($headRoot, is_string($options['out'] ?? null) ? $options['out'] : null);
            $headGraph = scanProjectAt($headRoot, $toolRoot, $headOutputRoot.'/reports', $noScan);
        }

        if ($baseArg === null) {
            if ($headRoot === null) {
                fwrite(STDERR, "Error: --base=<dir|graph.json> is required when --head is a JSON file.\n");
                exit(1);
            }
            $baseArg = detectPrimaryWorktree($headRoot);
            if ($baseArg === null) {
                fwrite(STDERR, "Error: Could not auto-detect primary git worktree. Pass --base=<dir|graph.json>.\n");
                exit(1);
            }
        }

        if (is_file($baseArg)) {
            $baseGraph = ArchitectureGraph::loadJson($baseArg);
        } elseif (is_dir($baseArg)) {
            $baseRoot = resolveProjectRoot($baseArg);
            $baseOutputRoot = resolveOutputRoot($baseRoot, null);
            $baseGraph = scanProjectAt($baseRoot, $toolRoot, $baseOutputRoot.'/reports', $noScan);
        } else {
            fwrite(STDERR, "Error: Base path not found: {$baseArg}\n");
            exit(1);
        }

        $diff = GraphDiff::compute($baseGraph, $headGraph, $includeImpact, $depth);
        $diff->saveJson($headOutputRoot.'/reports/diff.json');

        $diffRenderer = new DiffRenderer;
        $dotResult = $diffRenderer->writeFiles(
            $diff,
            $baseGraph,
            $headGraph,
            $headOutputRoot.'/graphs/diff.dot',
            'Architecture Diff',
            $renderSvg,
            $headRoot !== null ? basename($headRoot) : null,
        );

        if ($dotResult['svg_error'] !== null) {
            fwrite(STDERR, "Warning: {$dotResult['svg_error']}\n");
        }

        if ($format === 'json') {
            echo $diff->toJson()."\n";
        } elseif ($format === 'markdown') {
            echo $diffRenderer->renderMarkdown($diff)."\n";
        } else {
            echo $diffRenderer->renderText($diff)."\n";
        }
        exit(0);
    } catch (Throwable $e) {
        fwrite(STDERR, "Error: {$e->getMessage()}\n");
        exit(1);
    }
}

$projectRoot = resolveProjectRoot(is_string($options['project'] ?? null) ? $options['project'] : null);
$outputRoot = resolveOutputRoot($projectRoot, is_string($options['out'] ?? null) ? $options['out'] : null);
$reportsDir = $outputRoot.'/reports';
$graphsDir = $outputRoot.'/graphs';
$reportPath = $reportsDir.'/graph.json';

if ($command === 'path') {
    echo $outputRoot."\n";
    exit(0);
}

$projectLabel = basename($projectRoot);
$scanner = null;
$dotRenderer = new DotRenderer;
$treeRenderer = new TerminalTreeRenderer;

$bootstrapScanner = static function () use ($projectRoot, $toolRoot, &$scanner, &$projectLabel): LaravelScanner {
    if ($scanner instanceof LaravelScanner) {
        return $scanner;
    }

    $autoloadPath = $projectRoot.'/vendor/autoload.php';
    if (! is_file($autoloadPath)) {
        fwrite(STDERR, "Error: {$autoloadPath} not found. Run `composer install` in {$projectRoot} first.\n");
        exit(1);
    }

    require_once $autoloadPath;

    if (! class_exists(\PhpParser\ParserFactory::class) || ! method_exists(\PhpParser\ParserFactory::class, 'createForNewestSupportedVersion')) {
        fwrite(STDERR, "Error: nikic/php-parser ^5.0 is required. Run `composer install` in {$toolRoot} or in {$projectRoot}.\n");
        exit(1);
    }

    $app = require $projectRoot.'/bootstrap/app.php';
    /** @var Kernel $kernel */
    $kernel = $app->make(Kernel::class);
    $kernel->bootstrap();

    /** @var Router $router */
    $router = $app->make(Router::class);
    $projectLabel = basename($projectRoot).' ('.config('app.name', 'Laravel').')';
    $scanner = new LaravelScanner($router, $projectRoot, $app->version());

    return $scanner;
};

$loadOrScan = static function () use ($options, $reportPath, $bootstrapScanner, $reportsDir): ArchitectureGraph {
    if (isset($options['no-scan']) && is_file($reportPath)) {
        return ArchitectureGraph::loadJson($reportPath);
    }

    $activeScanner = $bootstrapScanner();
    $graph = $activeScanner->scan();
    $activeScanner->writeReports($graph, $reportsDir);

    return $graph;
};

try {
    switch ($command) {
        case 'scan':
            $activeScanner = $bootstrapScanner();
            $graph = $activeScanner->scan();
            $activeScanner->writeReports($graph, $reportsDir);
            $summary = $graph->summary();
            echo "Architecture scan complete for {$projectRoot}\n";
            echo "Reports: {$reportsDir}\n\n";
            printSummaryTable('Nodes by Layer', $summary['nodes_by_layer']);
            printSummaryTable('Edges by Kind', $summary['edges_by_kind']);
            echo "Total: {$summary['total_nodes']} nodes, {$summary['total_edges']} edges.\n";
            exit(0);

        case 'map':
            $graph = $loadOrScan();
            $rankdir = strtoupper(is_string($options['rankdir'] ?? null) ? $options['rankdir'] : 'LR') === 'TB' ? 'TB' : 'LR';
            $clean = ! isset($options['raw']);
            $result = $dotRenderer->writeFiles(
                graph: $graph,
                dotPath: $graphsDir.'/complete.dot',
                title: $projectLabel.' — Complete Architecture',
                renderSvg: ! isset($options['dot-only']),
                rankdir: $rankdir,
                projectLabel: $projectLabel,
                clean: $clean,
                groupByDomain: true,
            );
            echo "DOT: {$result['dot']}\n";
            if ($result['svg'] !== null) {
                echo "SVG: {$result['svg']}\n";
            } elseif ($result['svg_error'] !== null) {
                fwrite(STDERR, "Warning: {$result['svg_error']}\n");
            }
            exit(0);

        case 'dependencies':
            $graph = $loadOrScan();
            $target = $positionals[0] ?? null;
            if ($target !== null && $target !== '') {
                $matches = $graph->findNodeIds($target);
                if ($matches === []) {
                    fwrite(STDERR, "No node found matching '{$target}'.\n");
                    exit(1);
                }

                foreach ($matches as $nodeId) {
                    foreach ($treeRenderer->renderDependencies($graph, $nodeId) as $line) {
                        echo $line."\n";
                    }
                    echo "\n";
                }
                exit(0);
            }

            $phpSubgraph = $graph->phpDependenciesSubgraph();
            $clean = ! isset($options['raw']);
            $result = $dotRenderer->writeFiles(
                graph: $phpSubgraph,
                dotPath: $graphsDir.'/dependencies.dot',
                title: $projectLabel.' — PHP Dependencies',
                renderSvg: ! isset($options['dot-only']),
                projectLabel: $projectLabel,
                clean: $clean,
                groupByDomain: false,
            );
            $summary = $phpSubgraph->summary();
            echo "PHP dependency graph: {$summary['total_nodes']} classes, {$summary['total_edges']} edges.\n";
            echo "DOT: {$result['dot']}\n";
            if ($result['svg'] !== null) {
                echo "SVG: {$result['svg']}\n";
            } elseif ($result['svg_error'] !== null) {
                fwrite(STDERR, "Warning: {$result['svg_error']}\n");
            }
            exit(0);

        case 'feature':
            $feature = $positionals[0] ?? null;
            if ($feature === null || $feature === '') {
                fwrite(STDERR, "Usage: archlens feature <name>\n");
                exit(1);
            }

            $graph = $loadOrScan();
            $depth = max(1, (int) (is_string($options['depth'] ?? null) ? $options['depth'] : 3));
            $subgraph = $graph->featureSubgraph($feature, $depth);

            if ($subgraph->nodes() === []) {
                fwrite(STDERR, "No nodes matched feature '{$feature}'.\n");
                exit(1);
            }

            foreach ($treeRenderer->renderFeatureSummary($subgraph, $feature) as $line) {
                echo $line."\n";
            }

            $slug = strtolower(trim((string) preg_replace('/[^a-zA-Z0-9]+/', '-', $feature), '-')) ?: 'feature';
            $headline = ucwords(str_replace(['-', '_'], ' ', $feature));
            $clean = ! isset($options['raw']);
            $result = $dotRenderer->writeFiles(
                graph: $subgraph,
                dotPath: "{$graphsDir}/{$slug}.dot",
                title: $headline.' Feature — '.basename($projectRoot),
                renderSvg: ! isset($options['dot-only']),
                rankdir: 'TB',
                projectLabel: $projectLabel,
                clean: $clean,
                groupByDomain: false,
            );

            echo "\nDOT: {$result['dot']}\n";
            if ($result['svg'] !== null) {
                echo "SVG: {$result['svg']}\n";
            } elseif ($result['svg_error'] !== null) {
                fwrite(STDERR, "Warning: {$result['svg_error']}\n");
            }
            exit(0);

        case 'impact':
            $target = $positionals[0] ?? null;
            if ($target === null || $target === '') {
                fwrite(STDERR, "Usage: archlens impact <target> [--quickfix]\n");
                exit(1);
            }

            $graph = $loadOrScan();
            $targetIds = $graph->findNodeIds($target);
            if ($targetIds === []) {
                fwrite(STDERR, "No node found matching '{$target}'.\n");
                exit(1);
            }

            $depth = max(1, (int) (is_string($options['depth'] ?? null) ? $options['depth'] : 5));
            $levels = $graph->impactAnalysis($targetIds, $depth);

            $lines = isset($options['quickfix'])
                ? $treeRenderer->renderImpactQuickfix($graph, $levels)
                : $treeRenderer->renderImpact($graph, $targetIds, $levels);

            foreach ($lines as $line) {
                echo $line."\n";
            }
            exit(0);

        case 'context':
            $target = $positionals[0] ?? null;
            if ($target === null || $target === '') {
                fwrite(STDERR, "Usage: archlens context <target> [--depth=N] [--no-scan]\n");
                exit(1);
            }

            $graph = $loadOrScan();
            $targetIds = $graph->findNodeIds($target);
            if ($targetIds === []) {
                fwrite(STDERR, "No node found matching '{$target}'.\n");
                exit(1);
            }

            $depth = max(1, (int) (is_string($options['depth'] ?? null) ? $options['depth'] : 5));
            $levels = $graph->impactAnalysis($targetIds, $depth);

            foreach ($treeRenderer->renderContext($graph, $targetIds, $levels) as $line) {
                echo $line."\n";
            }
            exit(0);

        default:
            fwrite(STDERR, "Unknown command '{$command}'. Run `archlens --help` for usage.\n");
            exit(1);
    }
} catch (Throwable $e) {
    fwrite(STDERR, "Error: {$e->getMessage()}\n");
    exit(1);
}
