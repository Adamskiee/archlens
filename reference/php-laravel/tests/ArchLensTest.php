<?php

declare(strict_types=1);

namespace ArchLens\Tests;

use ArchLens\Adapters\Laravel\LaravelScanner;
use ArchLens\Adapters\Laravel\MigrationVisitor;
use ArchLens\Adapters\Laravel\PhpClassVisitor;
use ArchLens\Core\ArchitectureGraph;
use ArchLens\Core\DotRenderer;
use ArchLens\Core\TerminalTreeRenderer;
use ArchLens\Core\ViewerRenderer;
use Illuminate\Routing\Route;
use Illuminate\Routing\RouteCollection;
use Illuminate\Routing\Router;
use PhpParser\NodeTraverser;
use PhpParser\NodeVisitor\NameResolver;
use PhpParser\ParserFactory;
use PHPUnit\Framework\TestCase;

class ArchLensTest extends TestCase
{
    public function test_method_aware_impact_filters_unrelated_controller_routes(): void
    {
        $graph = new ArchitectureGraph;
        $graph->addNode('class:App\Events\MemberRemoved', 'MemberRemoved', 'event', 'App\Events\MemberRemoved');
        $graph->addNode('class:App\Actions\LeaveAction', 'LeaveAction', 'action', 'App\Actions\LeaveAction');
        $graph->addNode('class:App\Http\Controllers\MembershipController', 'MembershipController', 'controller', 'App\Http\Controllers\MembershipController');
        $graph->addNode('route:POST /leave', 'POST /leave', 'route');
        $graph->addNode('route:POST /join', 'POST /join', 'route');

        $graph->addEdge('class:App\Actions\LeaveAction', 'class:App\Events\MemberRemoved', 'dispatches_event', 'detected', 'dispatch', fromMethod: 'execute');
        $graph->addEdge('class:App\Http\Controllers\MembershipController', 'class:App\Actions\LeaveAction', 'type_hint', 'detected', 'leave', fromMethod: 'leave');
        $graph->addEdge('route:POST /leave', 'class:App\Http\Controllers\MembershipController', 'route_action', 'detected', 'leave');
        $graph->addEdge('route:POST /join', 'class:App\Http\Controllers\MembershipController', 'route_action', 'detected', 'join');

        $levels = $graph->impactAnalysis(['class:App\Events\MemberRemoved']);
        $depth3Labels = array_map(static fn (array $item): string => $item['node']['label'], $levels[3] ?? []);

        $this->assertSame(['POST /leave'], $depth3Labels);
    }

    public function test_load_json_is_backward_compatible_without_from_method(): void
    {
        $tmpFile = tempnam(sys_get_temp_dir(), 'archlens-test-');
        $this->assertNotFalse($tmpFile);

        $legacy = [
            'metadata' => ['scope' => 'legacy'],
            'nodes' => [
                ['id' => 'class:A', 'label' => 'A', 'layer' => 'action'],
                ['id' => 'class:B', 'label' => 'B', 'layer' => 'model'],
            ],
            'edges' => [
                ['from' => 'class:A', 'to' => 'class:B', 'kind' => 'type_hint'],
            ],
        ];

        file_put_contents($tmpFile, json_encode($legacy));

        try {
            $graph = ArchitectureGraph::loadJson($tmpFile);
            $edges = $graph->edges();
            $this->assertCount(1, $edges);
            $this->assertNull($edges[0]['from_method']);
        } finally {
            @unlink($tmpFile);
        }
    }

    public function test_php_class_visitor_extracts_policy_events_and_runtime_signals(): void
    {
        $code = <<<'PHP'
<?php
namespace App\Actions;

use App\Events\ItemUpdated;
use App\Models\Item;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;

class UpdateItemAction
{
    public function execute(Item $item): void
    {
        Gate::authorize('update', $item);

        DB::transaction(function () use ($item): void {
            Item::whereKey($item->id)->lockForUpdate()->firstOrFail();
            DB::afterCommit(fn () => ItemUpdated::dispatch($item));
        });
    }
}
PHP;

        $visitor = $this->parseCode($code);

        $this->assertCount(1, $visitor->policyReferences);
        $this->assertSame('update', $visitor->policyReferences[0]['ability']);
        $this->assertSame('App\Models\Item', $visitor->policyReferences[0]['model_fqcn']);
        $this->assertSame('execute', $visitor->policyReferences[0]['from_method']);

        $this->assertCount(1, $visitor->eventReferences);
        $this->assertSame('dispatches_event', $visitor->eventReferences[0]['kind']);
        $this->assertSame('App\Events\ItemUpdated', $visitor->eventReferences[0]['event_fqcn']);

        $signals = $visitor->classes[0]['signals'];
        $this->assertTrue($signals['uses_transaction']);
        $this->assertTrue($signals['uses_lock_for_update']);
        $this->assertTrue($signals['uses_after_commit']);
    }

    public function test_php_class_visitor_extracts_model_signals_and_user_can_checks(): void
    {
        $modelCode = <<<'PHP'
<?php
namespace App\Models;

class Item
{
    protected $fillable = ['public_id', 'title'];
    protected $hidden = ['secret'];

    protected static function booted(): void {}

    public function getRouteKeyName(): string
    {
        return 'public_id';
    }
}
PHP;

        $modelVisitor = $this->parseCode($modelCode);
        $signals = $modelVisitor->classes[0]['signals'];

        $this->assertSame(['public_id', 'title'], $signals['fillable']);
        $this->assertSame(['secret'], $signals['hidden']);
        $this->assertSame('public_id', $signals['route_key_name']);
        $this->assertTrue($signals['has_booted']);

        $middlewareCode = <<<'PHP'
<?php
namespace App\Http\Middleware;

use App\Models\Item;

class EnsureCanViewItem
{
    public function handle($request, $next)
    {
        $item = $request->route('item');
        if ($item instanceof Item && ! $request->user()->can('view', $item)) {
            abort(404);
        }

        return $next($request);
    }
}
PHP;

        $mwVisitor = $this->parseCode($middlewareCode);
        $this->assertCount(1, $mwVisitor->policyReferences);
        $this->assertSame('view', $mwVisitor->policyReferences[0]['ability']);
        $this->assertSame('App\Models\Item', $mwVisitor->policyReferences[0]['model_fqcn']);
    }

    public function test_context_renderer_outputs_markdown_packet(): void
    {
        $graph = new ArchitectureGraph;
        $graph->addNode('class:App\Models\Item', 'Item', 'model', 'App\Models\Item', 'app/Models/Item.php', 5, meta: [
            'signals' => [
                'fillable' => ['public_id'],
                'hidden' => ['secret'],
                'route_key_name' => 'public_id',
                'has_booted' => true,
            ],
        ]);
        $graph->addNode('route:GET /items/{item}', 'GET /items/{item}', 'route', meta: [
            'middleware' => ['web', 'auth'],
            'enforces_scope_bindings' => true,
        ]);
        $graph->addEdge('route:GET /items/{item}', 'class:App\Models\Item', 'route_action', 'detected', 'show');

        $levels = $graph->impactAnalysis(['class:App\Models\Item']);
        $markdown = implode("\n", (new TerminalTreeRenderer)->renderContext($graph, ['class:App\Models\Item'], $levels));

        $this->assertStringContainsString('# Architecture Context Packet', $markdown);
        $this->assertStringContainsString('$fillable=[public_id]', $markdown);
        $this->assertStringContainsString('$hidden=[secret]', $markdown);
        $this->assertStringContainsString('routeKey=public_id', $markdown);
        $this->assertStringContainsString('[scopeBindings]', $markdown);
        $this->assertStringContainsString('## Manual Verification Reminders', $markdown);
    }

    public function test_context_renderer_omits_trailing_colon_when_line_is_null(): void
    {
        $graph = new ArchitectureGraph;
        $graph->addNode('class:App\Models\Item', 'Item', 'model', 'App\Models\Item', 'app/Models/Item.php', null);

        $markdown = implode("\n", (new TerminalTreeRenderer)->renderContext($graph, ['class:App\Models\Item'], []));

        $this->assertStringContainsString('- **File:** `app/Models/Item.php`', $markdown);
        $this->assertStringNotContainsString('app/Models/Item.php:`', $markdown);
    }

    public function test_php_class_visitor_preserves_enclosing_class_around_anonymous_class(): void
    {
        $code = <<<'PHP'
<?php
namespace App\Services;

use App\Models\Item;
use App\Support\Helper;
use Illuminate\Support\Facades\Gate;

class OrderService
{
    public function process(Item $item): void
    {
        $anon = new class {
            public function helperMethod(): void {}
        };

        Gate::authorize('update', $item);
    }

    public function after(Helper $helper): void {}
}
PHP;

        $visitor = $this->parseCode($code);

        $this->assertCount(1, $visitor->classes);
        $this->assertSame('App\Services\OrderService', $visitor->classes[0]['fqcn']);
        $this->assertSame(['process', 'after'], $visitor->classes[0]['methods']);

        $this->assertCount(1, $visitor->policyReferences);
        $this->assertSame('App\Services\OrderService', $visitor->policyReferences[0]['from_fqcn']);
        $this->assertSame('process', $visitor->policyReferences[0]['from_method']);
        $this->assertSame('update', $visitor->policyReferences[0]['ability']);

        $helperRefs = array_values(array_filter(
            $visitor->classReferences,
            static fn (array $ref): bool => $ref['to_fqcn'] === 'App\Support\Helper' && $ref['kind'] === 'type_hint',
        ));
        $this->assertCount(1, $helperRefs);
        $this->assertSame('App\Services\OrderService', $helperRefs[0]['from_fqcn']);
        $this->assertSame('after', $helperRefs[0]['from_method']);
    }

    public function test_php_class_visitor_handles_root_facade_aliases(): void
    {
        $code = <<<'PHP'
<?php
namespace App\Actions;

use App\Events\OrderPlaced;
use App\Models\Order;

class PlaceOrderAction
{
    public function execute(Order $order): void
    {
        \Gate::authorize('create', $order);
        \DB::transaction(function () use ($order): void {
            \DB::afterCommit(fn () => \Event::dispatch(new OrderPlaced($order)));
        });
        \View::make('orders.show');
        \Redirect::route('orders.index');
        \URL::route('orders.show');
    }
}
PHP;

        $visitor = $this->parseCode($code);
        $signals = $visitor->classes[0]['signals'];

        $this->assertTrue($signals['uses_transaction']);
        $this->assertTrue($signals['uses_after_commit']);
        $this->assertCount(1, $visitor->policyReferences);
        $this->assertSame('create', $visitor->policyReferences[0]['ability']);
        $this->assertCount(1, $visitor->eventReferences);
        $this->assertSame('App\Events\OrderPlaced', $visitor->eventReferences[0]['event_fqcn']);
        $this->assertCount(1, $visitor->viewReferences);
        $this->assertSame('orders.show', $visitor->viewReferences[0]['name']);
        $this->assertCount(2, $visitor->routeReferences);
        $this->assertSame(['orders.index', 'orders.show'], array_column($visitor->routeReferences, 'route_name'));
    }

    public function test_migration_visitor_extracts_foreign_keys_across_nested_closures(): void
    {
        require_once __DIR__.'/fixtures/laravel_stubs.php';

        $code = <<<'PHP'
<?php
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class {
    public function up(): void
    {
        Schema::create('orders', function (Blueprint $table): void {
            $table->id();
            $table->after('id', function (Blueprint $table): void {
                $table->string('code');
            });
            $table->foreignId('user_id')->constrained('users');
            $table->foreign('account_id')->references('id')->on('accounts');
        });
    }
};
PHP;

        $visitor = $this->parseMigration($code);

        $this->assertArrayHasKey('orders', $visitor->tables);
        $this->assertCount(2, $visitor->foreignKeys);
        $this->assertSame('orders', $visitor->foreignKeys[0]['from_table']);
        $this->assertSame('users', $visitor->foreignKeys[0]['to_table']);
        $this->assertSame('user_id', $visitor->foreignKeys[0]['column']);
        $this->assertSame('detected', $visitor->foreignKeys[0]['confidence']);
        $this->assertSame('orders', $visitor->foreignKeys[1]['from_table']);
        $this->assertSame('accounts', $visitor->foreignKeys[1]['to_table']);
        $this->assertSame('account_id', $visitor->foreignKeys[1]['column']);
    }

    public function test_laravel_scanner_collects_parse_warnings_and_disambiguates_subdomain_routes(): void
    {
        require_once __DIR__.'/fixtures/laravel_stubs.php';

        $tmpDir = sys_get_temp_dir().'/archlens-scanner-test-'.uniqid();
        mkdir($tmpDir.'/app', 0755, true);
        mkdir($tmpDir.'/database/migrations', 0755, true);

        file_put_contents($tmpDir.'/app/Broken.php', "<?php\nclass Broken {");
        file_put_contents($tmpDir.'/database/migrations/2026_01_01_broken.php', "<?php\nSchema::create(");

        $router = new Router(new RouteCollection([
            new Route(['GET', 'HEAD'], 'dashboard', 'admin.example.com', 'admin.dashboard'),
            new Route(['GET', 'HEAD'], 'dashboard', 'app.example.com', 'app.dashboard'),
            new Route(['GET', 'HEAD'], 'health', null, 'health'),
        ]));

        try {
            $scanner = new LaravelScanner($router, $tmpDir);
            $graph = $scanner->scan();

            $warnings = $scanner->warnings();
            $this->assertCount(2, $warnings);
            $this->assertStringContainsString('app/Broken.php', $warnings[0]);
            $this->assertStringContainsString('database/migrations/2026_01_01_broken.php', $warnings[1]);

            $this->assertTrue($graph->hasNode('route:GET admin.example.com/dashboard'));
            $this->assertTrue($graph->hasNode('route:GET app.example.com/dashboard'));
            $this->assertTrue($graph->hasNode('route:GET /health'));
        } finally {
            @unlink($tmpDir.'/app/Broken.php');
            @unlink($tmpDir.'/database/migrations/2026_01_01_broken.php');
            @rmdir($tmpDir.'/app');
            @rmdir($tmpDir.'/database/migrations');
            @rmdir($tmpDir.'/database');
            @rmdir($tmpDir);
        }
    }

    public function test_atomic_writes_produce_valid_output_without_temp_files(): void
    {
        $tmpDir = sys_get_temp_dir().'/archlens-atomic-'.uniqid('', true);
        mkdir($tmpDir, 0755, true);

        try {
            $graph = new ArchitectureGraph;
            $graph->addNode('class:App\Models\Item', 'Item', 'model', 'App\Models\Item', 'app/Models/Item.php', 5);

            $jsonPath = $tmpDir.'/graph.json';
            $graph->saveJson($jsonPath);
            $this->assertFileExists($jsonPath);
            $loaded = ArchitectureGraph::loadJson($jsonPath);
            $this->assertTrue($loaded->hasNode('class:App\Models\Item'));

            $dotPath = $tmpDir.'/complete.dot';
            $dotResult = (new DotRenderer)->writeFiles(
                graph: $graph,
                dotPath: $dotPath,
                title: 'Atomic Test',
                renderSvg: false,
            );
            $this->assertSame($dotPath, $dotResult['dot']);
            $this->assertFileExists($dotPath);
            $this->assertStringContainsString('digraph ArchLens', (string) file_get_contents($dotPath));

            $viewerResult = (new ViewerRenderer)->writeViewer($tmpDir, 'Atomic Test');
            $this->assertFileExists($viewerResult['manifest']);
            $this->assertFileExists($viewerResult['index']);
            $manifest = json_decode((string) file_get_contents($viewerResult['manifest']), true);
            $this->assertIsArray($manifest);
            $this->assertSame('Atomic Test', $manifest['app']);

            $leftovers = glob($tmpDir.'/.archlens-*') ?: [];
            $this->assertSame([], $leftovers);
        } finally {
            foreach (glob($tmpDir.'/*') ?: [] as $file) {
                @unlink($file);
            }
            foreach (glob($tmpDir.'/.archlens-*') ?: [] as $file) {
                @unlink($file);
            }
            @rmdir($tmpDir);
        }
    }

    public function test_viewer_html_includes_svg_sanitization_and_safe_nvim_quoting(): void
    {
        $tmpDir = sys_get_temp_dir().'/archlens-viewer-'.uniqid('', true);
        mkdir($tmpDir, 0755, true);

        try {
            $result = (new ViewerRenderer)->writeViewer($tmpDir, 'Security Test');
            $html = (string) file_get_contents($result['index']);

            $this->assertStringContainsString('new DOMParser()', $html);
            $this->assertStringContainsString("'image/svg+xml'", $html);
            $this->assertStringContainsString("querySelectorAll('script, foreignObject')", $html);
            $this->assertStringContainsString("name.startsWith('on')", $html);
            $this->assertStringContainsString("value.startsWith('javascript:')", $html);
            $this->assertStringContainsString("lastIndexOf(':')", $html);
            $this->assertStringContainsString("replace(/'/g, \"'\\\\''\")", $html);
            $this->assertStringContainsString('shellQuote(file)', $html);
        } finally {
            foreach (glob($tmpDir.'/*') ?: [] as $file) {
                @unlink($file);
            }
            @rmdir($tmpDir);
        }
    }

    private function parseCode(string $code): PhpClassVisitor
    {
        $parser = (new ParserFactory)->createForNewestSupportedVersion();
        $stmts = $parser->parse($code);
        $this->assertNotNull($stmts);

        $stmts = (new NodeTraverser(new NameResolver))->traverse($stmts);
        $visitor = new PhpClassVisitor;
        (new NodeTraverser($visitor))->traverse($stmts);

        return $visitor;
    }

    private function parseMigration(string $code): MigrationVisitor
    {
        $parser = (new ParserFactory)->createForNewestSupportedVersion();
        $stmts = $parser->parse($code);
        $this->assertNotNull($stmts);

        $stmts = (new NodeTraverser(new NameResolver))->traverse($stmts);
        $visitor = new MigrationVisitor;
        (new NodeTraverser($visitor))->traverse($stmts);

        return $visitor;
    }
}
