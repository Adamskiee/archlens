<?php

declare(strict_types=1);

namespace ArchLens\Tests;

use ArchLens\Adapters\Laravel\LaravelScanner;
use Illuminate\Routing\Route;
use Illuminate\Routing\RouteCollection;
use Illuminate\Routing\Router;
use PHPUnit\Framework\TestCase;

class LaravelParityTest extends TestCase
{
    public function test_parity_fixture_matches_committed_golden_snapshot(): void
    {
        require_once __DIR__.'/fixtures/laravel_stubs.php';

        $fixtureRoot = realpath(__DIR__.'/../../../crates/archlens-adapters/tests/fixtures/laravel_parity');
        $this->assertIsString($fixtureRoot, 'Shared Laravel parity fixture directory must exist.');

        $snapshotPath = __DIR__.'/../../../crates/archlens-adapters/tests/fixtures/laravel_parity.php-reference.json';
        $this->assertFileExists($snapshotPath, 'Committed PHP reference parity snapshot must exist.');

        // Mirrors crates/archlens-adapters/tests/fixtures/laravel_parity/routes/web.php
        // without booting an external vendor/autoload.php or bootstrap/app.php.
        $router = new Router(new RouteCollection([
            new Route(['GET', 'HEAD'], 'orders', null, null, 'App\Http\Controllers\OrderController@index', ['web']),
            new Route(['POST'], 'orders', null, null, 'App\Http\Controllers\OrderController@store', ['web', 'auth']),
            new Route(['GET', 'HEAD'], 'orders/{order}', null, null, 'App\Http\Controllers\OrderController@show', ['web', 'auth'], true),
            new Route(['GET', 'HEAD'], 'dashboard', 'admin.example.com', null, 'App\Http\Controllers\Admin\OrderController@index', []),
            new Route(['GET', 'HEAD'], 'dashboard', 'app.example.com', null, 'App\Http\Controllers\OrderController@index', []),
        ]));

        $scanner = new LaravelScanner($router, $fixtureRoot);
        $graph = $scanner->scan();

        $this->assertSame([], $scanner->warnings(), 'Parity fixture should scan cleanly without warnings.');

        $actual = $graph->toArray();
        unset($actual['metadata']);
        usort($actual['edges'], static fn (array $a, array $b): int => strcmp(
            implode('|', [$a['from'], $a['to'], $a['kind'], $a['label'] ?? '', $a['from_method'] ?? '']),
            implode('|', [$b['from'], $b['to'], $b['kind'], $b['label'] ?? '', $b['from_method'] ?? '']),
        ));

        $expected = json_decode((string) file_get_contents($snapshotPath), true);
        $this->assertIsArray($expected);
        $this->assertSame($expected, $actual);
    }
}
