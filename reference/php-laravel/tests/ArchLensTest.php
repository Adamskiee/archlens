<?php

declare(strict_types=1);

namespace ArchLens\Tests;

use ArchLens\Adapters\Laravel\PhpClassVisitor;
use ArchLens\Core\ArchitectureGraph;
use ArchLens\Core\TerminalTreeRenderer;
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
}
