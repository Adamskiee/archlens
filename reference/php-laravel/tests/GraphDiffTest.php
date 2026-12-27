<?php

declare(strict_types=1);

use ArchLens\Core\ArchitectureGraph;
use ArchLens\Core\DiffRenderer;
use ArchLens\Core\GraphDiff;
use ArchLens\Core\ViewerRenderer;
use PHPUnit\Framework\TestCase;
use Symfony\Component\Process\Process;

final class GraphDiffTest extends TestCase
{
    private string $tempDir;

    protected function setUp(): void
    {
        $this->tempDir = sys_get_temp_dir().'/archlens-diff-test-'.getmypid().'-'.uniqid('', true);
        mkdir($this->tempDir, 0755, true);
    }

    protected function tearDown(): void
    {
        if (! is_dir($this->tempDir)) {
            return;
        }
        $iterator = new RecursiveIteratorIterator(
            new RecursiveDirectoryIterator($this->tempDir, FilesystemIterator::SKIP_DOTS),
            RecursiveIteratorIterator::CHILD_FIRST,
        );
        foreach ($iterator as $item) {
            if ($item->isDir()) {
                rmdir($item->getPathname());
            } else {
                unlink($item->getPathname());
            }
        }
        rmdir($this->tempDir);
    }

    public function test_empty_diff_ignores_line_and_edge_location_shifts(): void
    {
        $base = new ArchitectureGraph;
        $base->addNode('ctrl:A', 'A', 'controller', null, 'app/A.php', 10, 'Users');
        $base->addNode('act:B', 'B', 'action', null, 'app/B.php', 20, 'Users');
        $base->addEdge('ctrl:A', 'act:B', 'calls', 'detected', null, 'app/A.php', 12, 'store');

        $head = new ArchitectureGraph;
        $head->addNode('ctrl:A', 'A', 'controller', null, 'app/A.php', 55, 'Users');
        $head->addNode('act:B', 'B', 'action', null, 'app/B.php', 99, 'Users');
        $head->addEdge('ctrl:A', 'act:B', 'calls', 'detected', null, 'app/MovedA.php', 77, 'store');

        $diff = GraphDiff::compute($base, $head);

        $this->assertTrue($diff->isEmpty());
        $this->assertSame('No architectural changes detected.', (new DiffRenderer)->renderText($diff));
    }

    public function test_detects_nodes_edges_meta_signals_and_impact(): void
    {
        $base = new ArchitectureGraph;
        $base->addNode('ctrl:Caller', 'Caller', 'controller', null, 'app/Caller.php', 1, 'Billing');
        $base->addNode('svc:Removed', 'Removed', 'service', null, 'app/Removed.php', 1, 'Billing');
        $base->addNode('act:Shared', 'Shared', 'action', null, 'app/Shared.php', 1, 'Billing', [
            'signals' => [
                'uses_transaction' => false,
                'extensions' => ['laravel' => ['route_key' => 'id']],
            ],
        ]);
        $base->addEdge('ctrl:Caller', 'act:Shared', 'calls', 'inferred');
        $base->addEdge('ctrl:Caller', 'svc:Removed', 'calls', 'detected');

        $head = new ArchitectureGraph;
        $head->addNode('ctrl:Caller', 'Caller', 'controller', null, 'app/Caller.php', 1, 'Billing');
        $head->addNode('job:Added', 'Added', 'job', null, 'app/Added.php', 1, 'Billing');
        $head->addNode('act:Shared', 'Shared', 'action', null, 'app/Shared.php', 1, 'Billing', [
            'signals' => [
                'uses_transaction' => true,
                'extensions' => ['laravel' => ['route_key' => 'uuid']],
            ],
        ]);
        $head->addEdge('ctrl:Caller', 'act:Shared', 'calls', 'detected');
        $head->addEdge('act:Shared', 'job:Added', 'dispatches_job', 'detected');

        $diff = GraphDiff::compute($base, $head, includeImpact: true, maxDepth: 3);
        $data = $diff->toArray();

        $this->assertFalse($diff->isEmpty());
        $this->assertSame(1, $data['summary']['added_nodes']);
        $this->assertSame(1, $data['summary']['removed_nodes']);
        $this->assertSame(1, $data['summary']['modified_nodes']);
        $this->assertSame(1, $data['summary']['added_edges']);
        $this->assertSame(1, $data['summary']['removed_edges']);
        $this->assertSame(1, $data['summary']['modified_edges']);
        $this->assertSame(['signals'], $data['nodes']['modified'][0]['changed_fields']);
        $this->assertSame('extensions.laravel.route_key', $data['nodes']['modified'][0]['signal_changes'][0]['field']);
        $this->assertSame('uses_transaction', $data['nodes']['modified'][0]['signal_changes'][1]['field']);
        $this->assertSame('ctrl:Caller', $data['impact']['removed_on_base'][0]['node_id']);
        $this->assertSame('ctrl:Caller', $data['impact']['modified_on_head'][0]['node_id']);

        $renderer = new DiffRenderer;
        $this->assertStringContainsString('signal uses_transaction', $renderer->renderText($diff));
        $this->assertStringContainsString('## Modified Nodes', $renderer->renderMarkdown($diff));
        $dot = $renderer->renderDot($diff, $base, $head);
        $this->assertStringContainsString('subgraph cluster_domain_billing', $dot);
        $this->assertStringContainsString('label="Billing Domain";', $dot);
        $this->assertStringContainsString('subgraph cluster_legend', $dot);
        $this->assertStringContainsString('«Action»', $dot);
        $this->assertStringContainsString('tooltip="app/Shared.php:1"', $dot);
        $this->assertStringContainsString('#16A34A', $dot);
        $this->assertStringContainsString('#DC2626', $dot);
        $this->assertStringContainsString('#D97706', $dot);
        $this->assertStringContainsString('dashed', $dot);
    }

    public function test_viewer_renderer_labels_and_orders_diff_after_complete(): void
    {
        $graphsDir = $this->tempDir.'/graphs';
        mkdir($graphsDir, 0755, true);
        file_put_contents($graphsDir.'/dependencies.svg', '<svg></svg>');
        file_put_contents($graphsDir.'/diff.svg', '<svg></svg>');
        file_put_contents($graphsDir.'/complete.svg', '<svg></svg>');
        file_put_contents($graphsDir.'/billing.svg', '<svg></svg>');

        $viewer = new ViewerRenderer;
        $result = $viewer->writeViewer($graphsDir, 'Test App');
        $manifest = json_decode((string) file_get_contents($result['manifest']), true);

        $ids = array_column($manifest['graphs'], 'id');
        $titles = array_column($manifest['graphs'], 'title');
        $this->assertSame(['complete', 'diff', 'dependencies', 'billing'], $ids);
        $this->assertSame('Architecture Diff', $titles[1]);
    }

    public function test_cli_diff_handles_empty_json_and_errors(): void
    {
        $runner = dirname(__DIR__).'/bin/runner.php';
        $basePath = $this->tempDir.'/base.json';
        $headPath = $this->tempDir.'/head.json';
        $outDir = $this->tempDir.'/out';

        $graph = new ArchitectureGraph;
        $graph->addNode('model:User', 'User', 'model', null, 'app/Models/User.php', 1, 'Users');
        $graph->saveJson($basePath);
        $graph->saveJson($headPath);

        $process = new Process([
            PHP_BINARY,
            $runner,
            'diff',
            '--base='.$basePath,
            '--head='.$headPath,
            '--out='.$outDir,
            '--dot-only',
        ]);
        $process->run();

        $this->assertSame(0, $process->getExitCode(), $process->getErrorOutput());
        $this->assertStringContainsString('No architectural changes detected.', $process->getOutput());
        $this->assertFileExists($outDir.'/reports/diff.json');
        $this->assertFileExists($outDir.'/graphs/diff.dot');

        $missing = new Process([
            PHP_BINARY,
            $runner,
            'diff',
            '--base='.$this->tempDir.'/missing.json',
            '--head='.$headPath,
            '--out='.$outDir,
            '--dot-only',
        ]);
        $missing->run();
        $this->assertSame(1, $missing->getExitCode());
    }
}
