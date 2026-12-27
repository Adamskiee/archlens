<?php

namespace ArchLens\Adapters\Laravel;

use ArchLens\Core\ArchitectureGraph;
use ArchLens\Core\ScannerInterface;
use Closure;
use Illuminate\Routing\Route;
use Illuminate\Routing\Router;
use Illuminate\Support\Str;
use PhpParser\Error as PhpParserError;
use PhpParser\NodeTraverser;
use PhpParser\NodeVisitor\NameResolver;
use PhpParser\Parser;
use PhpParser\ParserFactory;
use RecursiveDirectoryIterator;
use RecursiveIteratorIterator;
use ReflectionFunction;
use RuntimeException;
use SplFileInfo;

class LaravelScanner implements ScannerInterface
{
    private Parser $parser;

    /** @var array<string, PhpClassVisitor> */
    private array $routeFileCache = [];

    /** @var list<string> */
    private array $warnings = [];

    public function __construct(
        private readonly Router $router,
        private readonly string $projectRoot,
        private readonly string $laravelVersion = '',
    ) {
        if (! class_exists(ParserFactory::class)) {
            throw new RuntimeException('nikic/php-parser is required in the target project vendor/ directory.');
        }

        $this->parser = (new ParserFactory)->createForNewestSupportedVersion();
    }

    public function name(): string
    {
        return 'laravel';
    }

    public function supports(string $projectRoot): bool
    {
        return is_file($projectRoot.'/artisan') && is_file($projectRoot.'/bootstrap/app.php');
    }

    public function watchPaths(): array
    {
        return ['app', 'routes', 'database/migrations'];
    }

    /**
     * @return list<string>
     */
    public function warnings(): array
    {
        return $this->warnings;
    }

    public function scan(): ArchitectureGraph
    {
        $graph = new ArchitectureGraph;
        $graph->setMetadata([
            'project_root' => $this->projectRoot,
            'generated_at' => date(DATE_ATOM),
            'php_version' => PHP_VERSION,
            'laravel_version' => $this->laravelVersion,
            'scope' => 'php-laravel-v1',
        ]);

        $this->routeFileCache = [];
        $this->warnings = [];

        $scannedClasses = $this->scanAppPhpFiles($graph);
        $this->scanMigrations($graph);
        $this->linkModelsToTables($graph, $scannedClasses);
        $routesByName = $this->scanRoutes($graph);
        $this->linkPhpReferences($graph, $scannedClasses, $routesByName);

        return $graph;
    }

    public function writeReports(ArchitectureGraph $graph, string $reportsDir): void
    {
        if (! is_dir($reportsDir) && ! mkdir($reportsDir, 0755, true) && ! is_dir($reportsDir)) {
            throw new RuntimeException("Unable to create reports directory: {$reportsDir}");
        }

        $graph->saveJson($reportsDir.'/graph.json');

        $routes = [];
        $classes = [];
        foreach ($graph->nodes() as $node) {
            if ($node['layer'] === 'route') {
                $routes[] = $node;
            } elseif ($node['fqcn'] !== null) {
                $classes[] = $node;
            }
        }

        $relationships = array_values(array_filter(
            $graph->edges(),
            static fn (array $edge): bool => in_array($edge['kind'], ['eloquent_relation', 'model_table', 'foreign_key'], true),
        ));

        $this->writeJsonFile($reportsDir.'/routes.json', $routes);
        $this->writeJsonFile($reportsDir.'/classes.json', $classes);
        $this->writeJsonFile($reportsDir.'/relationships.json', $relationships);
    }

    /**
     * @return array<string, array{file: string, visitor: PhpClassVisitor, class_info: array<string, mixed>}>
     */
    private function scanAppPhpFiles(ArchitectureGraph $graph): array
    {
        $appPath = $this->projectRoot.'/app';
        $scannedClasses = [];

        foreach ($this->findPhpFiles($appPath) as $absolutePath) {
            $relativePath = $this->relativePath($absolutePath);

            $visitor = $this->parsePhpFile($absolutePath);
            if ($visitor === null) {
                continue;
            }

            foreach ($visitor->classes as $classInfo) {
                $fqcn = $classInfo['fqcn'];
                $nodeId = "class:{$fqcn}";
                $layer = $this->classifyLayer($fqcn, $classInfo['extends'], $relativePath);
                $domain = $this->inferDomainFromPath($relativePath);

                $graph->addNode(
                    id: $nodeId,
                    label: $classInfo['short_name'],
                    layer: $layer,
                    fqcn: $fqcn,
                    file: $relativePath,
                    line: $classInfo['line'],
                    domain: $domain,
                    meta: [
                        'kind' => $classInfo['kind'],
                        'extends' => $classInfo['extends'],
                        'implements' => $classInfo['implements'],
                        'traits' => $classInfo['traits'],
                        'methods' => $classInfo['methods'],
                        'table' => $classInfo['table'],
                        'signals' => $classInfo['signals'] ?? [],
                    ],
                );

                $scannedClasses[$fqcn] = [
                    'file' => $relativePath,
                    'visitor' => $visitor,
                    'class_info' => $classInfo,
                ];
            }
        }

        return $scannedClasses;
    }

    private function scanMigrations(ArchitectureGraph $graph): void
    {
        $migrationsPath = $this->projectRoot.'/database/migrations';
        if (! is_dir($migrationsPath)) {
            return;
        }

        foreach ($this->findPhpFiles($migrationsPath) as $absolutePath) {
            $relativePath = $this->relativePath($absolutePath);
            $code = @file_get_contents($absolutePath);
            if ($code === false) {
                $this->warnings[] = "Failed to read migration file: {$relativePath}";

                continue;
            }

            try {
                $stmts = $this->parser->parse($code);
            } catch (PhpParserError $e) {
                $this->warnings[] = "Failed to parse migration file {$relativePath}: {$e->getMessage()}";

                continue;
            }

            if ($stmts === null) {
                continue;
            }

            $visitor = new MigrationVisitor;
            $stmts = (new NodeTraverser(new NameResolver))->traverse($stmts);
            (new NodeTraverser($visitor))->traverse($stmts);

            foreach ($visitor->tables as $table) {
                $graph->addNode(
                    id: "table:{$table['name']}",
                    label: $table['name'],
                    layer: 'table',
                    file: $relativePath,
                    line: $table['line'],
                    domain: $this->inferDomainFromTable($table['name']),
                    meta: ['operation' => $table['operation']],
                );
            }

            foreach ($visitor->foreignKeys as $fk) {
                $fromId = "table:{$fk['from_table']}";
                $toId = "table:{$fk['to_table']}";

                if (! $graph->hasNode($toId)) {
                    $graph->addNode(
                        id: $toId,
                        label: $fk['to_table'],
                        layer: 'table',
                        domain: $this->inferDomainFromTable($fk['to_table']),
                    );
                }

                $graph->addEdge(
                    from: $fromId,
                    to: $toId,
                    kind: 'foreign_key',
                    confidence: $fk['confidence'],
                    label: $fk['column'],
                    file: $relativePath,
                    line: $fk['line'],
                );
            }
        }
    }

    /**
     * @param  array<string, array{file: string, visitor: PhpClassVisitor, class_info: array<string, mixed>}>  $scannedClasses
     */
    private function linkModelsToTables(ArchitectureGraph $graph, array $scannedClasses): void
    {
        foreach ($scannedClasses as $fqcn => $entry) {
            $nodeId = "class:{$fqcn}";
            $node = $graph->node($nodeId);
            if ($node === null || $node['layer'] !== 'model') {
                continue;
            }

            $explicitTable = $entry['class_info']['table'];
            $tableName = is_string($explicitTable) && $explicitTable !== ''
                ? $explicitTable
                : Str::snake(Str::pluralStudly($entry['class_info']['short_name']));

            $tableId = "table:{$tableName}";
            $confidence = is_string($explicitTable) && $explicitTable !== '' ? 'detected' : 'inferred';

            if (! $graph->hasNode($tableId)) {
                $graph->addNode(
                    id: $tableId,
                    label: $tableName,
                    layer: 'table',
                    domain: $node['domain'],
                );
            }

            $graph->addEdge(
                from: $nodeId,
                to: $tableId,
                kind: 'model_table',
                confidence: $confidence,
                label: $tableName,
                file: $entry['file'],
                line: $entry['class_info']['line'],
            );
        }
    }

    /**
     * @return array<string, string>
     */
    private function scanRoutes(ArchitectureGraph $graph): array
    {
        $routesByName = [];

        /** @var Route $route */
        foreach ($this->router->getRoutes()->getRoutes() as $route) {
            $uri = '/'.ltrim($route->uri(), '/');

            if ($uri === '/up' || $route->getName() === 'storage.local') {
                continue;
            }

            $methods = array_values(array_diff($route->methods(), ['HEAD']));
            $methodLabel = implode('|', $methods !== [] ? $methods : $route->methods());
            $domainName = $route->getDomain();
            $routeKey = $domainName !== null && $domainName !== ''
                ? "{$domainName}{$uri}"
                : $uri;
            $routeId = "route:{$methodLabel} {$routeKey}";
            $routeName = $route->getName();
            $actionName = $route->getActionName();
            $uses = $route->getAction()['uses'] ?? null;

            $routeFile = null;
            $routeLine = null;
            $closureEndLine = null;

            if ($uses instanceof Closure) {
                $ref = new ReflectionFunction($uses);
                $fileName = $ref->getFileName();
                if (is_string($fileName) && str_starts_with($fileName, $this->projectRoot)) {
                    $routeFile = $this->relativePath($fileName);
                    $routeLine = $ref->getStartLine() ?: null;
                    $closureEndLine = $ref->getEndLine() ?: null;
                }
            }

            $controllerFqcn = null;
            $controllerMethod = null;
            if (is_string($actionName) && $actionName !== 'Closure') {
                if (str_contains($actionName, '@')) {
                    [$controllerFqcn, $controllerMethod] = explode('@', $actionName, 2);
                } else {
                    $controllerFqcn = $actionName;
                    $controllerMethod = '__invoke';
                }
                $controllerFqcn = ltrim($controllerFqcn, '\\');
            }

            $domain = $this->inferDomainFromRoute($uri, $routeName, $controllerFqcn, $routeFile);

            $graph->addNode(
                id: $routeId,
                label: $routeName ? "{$methodLabel} {$routeKey} ({$routeName})" : "{$methodLabel} {$routeKey}",
                layer: 'route',
                file: $routeFile,
                line: $routeLine,
                domain: $domain,
                meta: [
                    'methods' => $methods,
                    'uri' => $uri,
                    'domain' => $domainName,
                    'name' => $routeName,
                    'action' => $actionName,
                    'middleware' => $route->gatherMiddleware(),
                    'enforces_scope_bindings' => method_exists($route, 'enforcesScopedBindings') && $route->enforcesScopedBindings(),
                ],
            );

            if ($routeName !== null) {
                $routesByName[$routeName] = $routeId;
            }

            if ($controllerFqcn !== null) {
                $controllerNodeId = "class:{$controllerFqcn}";
                if ($graph->hasNode($controllerNodeId)) {
                    $graph->addEdge(
                        from: $routeId,
                        to: $controllerNodeId,
                        kind: 'route_action',
                        confidence: 'detected',
                        label: $controllerMethod,
                        file: $routeFile,
                        line: $routeLine,
                    );
                }
            } elseif ($routeFile !== null && $routeLine !== null && $closureEndLine !== null) {
                $this->linkClosureRouteBody($graph, $routeId, $this->projectRoot.'/'.$routeFile, $routeFile, $routeLine, $closureEndLine);
            }

            foreach ($route->gatherMiddleware() as $middleware) {
                if (! is_string($middleware) || $middleware === '') {
                    continue;
                }

                $middlewareBase = explode(':', $middleware, 2)[0];
                $middlewareClassId = 'class:'.ltrim($middlewareBase, '\\');

                if ($graph->hasNode($middlewareClassId)) {
                    $targetId = $middlewareClassId;
                } else {
                    $targetId = "middleware:{$middleware}";
                    $graph->addNode(
                        id: $targetId,
                        label: $middleware,
                        layer: 'middleware',
                    );
                }

                $graph->addEdge(
                    from: $routeId,
                    to: $targetId,
                    kind: 'route_middleware',
                    confidence: 'detected',
                    label: null,
                    file: $routeFile,
                    line: $routeLine,
                );
            }
        }

        return $routesByName;
    }

    private function linkClosureRouteBody(
        ArchitectureGraph $graph,
        string $routeId,
        string $absolutePath,
        string $relativePath,
        int $startLine,
        int $endLine,
    ): void {
        if (! isset($this->routeFileCache[$absolutePath])) {
            $parsed = $this->parsePhpFile($absolutePath);
            if ($parsed === null) {
                return;
            }
            $this->routeFileCache[$absolutePath] = $parsed;
        }

        $visitor = $this->routeFileCache[$absolutePath];

        foreach ($visitor->viewReferences as $ref) {
            if ($ref['line'] < $startLine || $ref['line'] > $endLine) {
                continue;
            }

            $targetId = $this->ensureViewOrPageNode($graph, $ref['name'], $ref['kind']);
            $graph->addEdge(
                from: $routeId,
                to: $targetId,
                kind: $ref['kind'],
                confidence: 'detected',
                label: $ref['name'],
                file: $relativePath,
                line: $ref['line'],
            );
        }

        foreach ($visitor->classReferences as $ref) {
            if ($ref['line'] < $startLine || $ref['line'] > $endLine || $ref['kind'] === 'imports') {
                continue;
            }

            $targetId = "class:{$ref['to_fqcn']}";
            if ($graph->hasNode($targetId)) {
                $graph->addEdge(
                    from: $routeId,
                    to: $targetId,
                    kind: $ref['kind'],
                    confidence: 'detected',
                    label: $ref['label'],
                    file: $relativePath,
                    line: $ref['line'],
                );
            }
        }
    }

    /**
     * @param  array<string, array{file: string, visitor: PhpClassVisitor, class_info: array<string, mixed>}>  $scannedClasses
     * @param  array<string, string>  $routesByName
     */
    private function linkPhpReferences(ArchitectureGraph $graph, array $scannedClasses, array $routesByName): void
    {
        $policyMap = [];
        foreach ($scannedClasses as $entry) {
            foreach ($entry['visitor']->policyRegistrations as $reg) {
                $policyMap[$reg['model_fqcn']] = $reg['policy_fqcn'];
            }
        }

        foreach ($scannedClasses as $fqcn => $entry) {
            $fromId = "class:{$fqcn}";
            $visitor = $entry['visitor'];
            $file = $entry['file'];

            $strongTargets = [];
            foreach ($visitor->classReferences as $ref) {
                if ($ref['from_fqcn'] !== $fqcn || $ref['kind'] === 'imports') {
                    continue;
                }

                $toId = "class:{$ref['to_fqcn']}";
                if (! $graph->hasNode($toId)) {
                    continue;
                }

                $strongTargets[$toId] = true;
                $graph->addEdge(
                    from: $fromId,
                    to: $toId,
                    kind: $ref['kind'],
                    confidence: 'detected',
                    label: $ref['label'],
                    file: $file,
                    line: $ref['line'],
                    fromMethod: $ref['from_method'] ?? null,
                );
            }

            foreach ($visitor->classReferences as $ref) {
                if ($ref['from_fqcn'] !== $fqcn || $ref['kind'] !== 'imports') {
                    continue;
                }

                $toId = "class:{$ref['to_fqcn']}";
                if (! $graph->hasNode($toId) || isset($strongTargets[$toId])) {
                    continue;
                }

                $graph->addEdge(
                    from: $fromId,
                    to: $toId,
                    kind: 'imports',
                    confidence: 'detected',
                    label: null,
                    file: $file,
                    line: $ref['line'],
                    fromMethod: $ref['from_method'] ?? null,
                );
            }

            foreach ($visitor->policyReferences as $ref) {
                if ($ref['from_fqcn'] !== $fqcn) {
                    continue;
                }

                $policyFqcn = $policyMap[$ref['model_fqcn']] ?? $this->guessPolicyFqcn($ref['model_fqcn']);
                if ($policyFqcn === null) {
                    continue;
                }

                $policyId = "class:{$policyFqcn}";
                if (! $graph->hasNode($policyId)) {
                    continue;
                }

                $confidence = isset($policyMap[$ref['model_fqcn']]) ? 'detected' : 'inferred';
                $graph->addEdge(
                    from: $fromId,
                    to: $policyId,
                    kind: 'authorizes_policy',
                    confidence: $confidence,
                    label: $ref['ability'],
                    file: $file,
                    line: $ref['line'],
                    fromMethod: $ref['from_method'] ?? null,
                );
            }

            foreach ($visitor->eventReferences as $ref) {
                $eventId = "class:{$ref['event_fqcn']}";
                $actorId = "class:{$ref['from_fqcn']}";
                if (! $graph->hasNode($eventId) || ! $graph->hasNode($actorId)) {
                    continue;
                }

                if ($ref['kind'] === 'listens_to_event') {
                    $graph->addEdge(
                        from: $actorId,
                        to: $eventId,
                        kind: 'listens_to_event',
                        confidence: 'detected',
                        label: $ref['label'],
                        file: $file,
                        line: $ref['line'],
                        fromMethod: $ref['from_method'] ?? null,
                    );
                } else {
                    $graph->addEdge(
                        from: $actorId,
                        to: $eventId,
                        kind: 'dispatches_event',
                        confidence: 'detected',
                        label: $ref['label'],
                        file: $file,
                        line: $ref['line'],
                        fromMethod: $ref['from_method'] ?? null,
                    );
                }
            }

            $node = $graph->node($fromId);
            if ($node !== null && $node['layer'] === 'listener') {
                foreach ($visitor->classReferences as $ref) {
                    if ($ref['from_fqcn'] === $fqcn && $ref['kind'] === 'type_hint' && $ref['label'] === 'handle') {
                        $eventId = "class:{$ref['to_fqcn']}";
                        $eventNode = $graph->node($eventId);
                        if ($eventNode !== null && $eventNode['layer'] === 'event') {
                            $graph->addEdge(
                                from: $fromId,
                                to: $eventId,
                                kind: 'listens_to_event',
                                confidence: 'inferred',
                                label: 'handle()',
                                file: $file,
                                line: $ref['line'],
                                fromMethod: 'handle',
                            );
                        }
                    }
                }
            }

            foreach ($visitor->eloquentRelations as $rel) {
                if ($rel['from_fqcn'] !== $fqcn) {
                    continue;
                }

                $toId = "class:{$rel['to_fqcn']}";
                if (! $graph->hasNode($toId)) {
                    continue;
                }

                $graph->addEdge(
                    from: $fromId,
                    to: $toId,
                    kind: 'eloquent_relation',
                    confidence: 'detected',
                    label: $rel['method'] ? "{$rel['relation']}:{$rel['method']}()" : $rel['relation'],
                    file: $file,
                    line: $rel['line'],
                );
            }

            foreach ($visitor->viewReferences as $ref) {
                if ($ref['from_fqcn'] !== $fqcn) {
                    continue;
                }

                $targetId = $this->ensureViewOrPageNode($graph, $ref['name'], $ref['kind']);
                $graph->addEdge(
                    from: $fromId,
                    to: $targetId,
                    kind: $ref['kind'],
                    confidence: 'detected',
                    label: $ref['name'],
                    file: $file,
                    line: $ref['line'],
                );
            }

            foreach ($visitor->routeReferences as $ref) {
                if ($ref['from_fqcn'] !== $fqcn) {
                    continue;
                }

                $targetRouteId = $routesByName[$ref['route_name']] ?? null;
                if ($targetRouteId === null) {
                    continue;
                }

                $graph->addEdge(
                    from: $fromId,
                    to: $targetRouteId,
                    kind: 'references_route',
                    confidence: 'detected',
                    label: $ref['route_name'],
                    file: $file,
                    line: $ref['line'],
                );
            }
        }
    }

    private function guessPolicyFqcn(string $modelFqcn): ?string
    {
        $short = str_contains($modelFqcn, '\\')
            ? substr($modelFqcn, strrpos($modelFqcn, '\\') + 1)
            : $modelFqcn;

        return "App\\Policies\\{$short}Policy";
    }

    private function ensureViewOrPageNode(ArchitectureGraph $graph, string $name, string $kind): string
    {
        if ($kind === 'renders_page') {
            $id = "page:{$name}";
            $domain = str_contains($name, '/') ? Str::studly(explode('/', $name, 2)[0]) : null;
            $candidateFile = "resources/js/pages/{$name}.tsx";
            $file = is_file($this->projectRoot.'/'.$candidateFile) ? $candidateFile : null;

            $graph->addNode(
                id: $id,
                label: $name,
                layer: 'page',
                file: $file,
                domain: $domain,
            );

            return $id;
        }

        $id = "view:{$name}";
        $bladePath = 'resources/views/'.str_replace('.', '/', $name).'.blade.php';
        $file = is_file($this->projectRoot.'/'.$bladePath) ? $bladePath : null;

        $graph->addNode(
            id: $id,
            label: $name,
            layer: 'view',
            file: $file,
        );

        return $id;
    }

    private function parsePhpFile(string $absolutePath): ?PhpClassVisitor
    {
        $relativePath = $this->relativePath($absolutePath);
        $code = @file_get_contents($absolutePath);
        if ($code === false) {
            $this->warnings[] = "Failed to read PHP file: {$relativePath}";

            return null;
        }

        try {
            $stmts = $this->parser->parse($code);
        } catch (PhpParserError $e) {
            $this->warnings[] = "Failed to parse PHP file {$relativePath}: {$e->getMessage()}";

            return null;
        }

        if ($stmts === null) {
            return null;
        }

        $visitor = new PhpClassVisitor;
        $stmts = (new NodeTraverser(new NameResolver))->traverse($stmts);
        (new NodeTraverser($visitor))->traverse($stmts);

        return $visitor;
    }

    private function classifyLayer(string $fqcn, ?string $extends, string $relativePath): string
    {
        $normalizedPath = str_replace('\\', '/', $relativePath);

        return match (true) {
            str_contains($normalizedPath, '/Controllers/') || str_ends_with($fqcn, 'Controller') => 'controller',
            str_contains($normalizedPath, '/Middleware/') => 'middleware',
            str_contains($normalizedPath, '/Requests/') || ($extends !== null && str_ends_with($extends, 'FormRequest')) => 'request',
            str_contains($normalizedPath, '/Actions/') || str_ends_with($fqcn, 'Action') => 'action',
            str_contains($normalizedPath, '/Policies/') || str_ends_with($fqcn, 'Policy') => 'policy',
            str_contains($normalizedPath, '/Queries/') || str_ends_with($fqcn, 'Query') => 'query',
            str_contains($normalizedPath, '/Services/') || str_contains($normalizedPath, '/Repositories/') => 'service',
            str_contains($normalizedPath, '/Models/') || ($extends !== null && (str_ends_with($extends, '\Model') || str_ends_with($extends, '\Authenticatable'))) => 'model',
            str_contains($normalizedPath, '/Events/') => 'event',
            str_contains($normalizedPath, '/Listeners/') => 'listener',
            str_contains($normalizedPath, '/Jobs/') => 'job',
            str_contains($normalizedPath, '/Notifications/') => 'notification',
            str_contains($normalizedPath, '/Mail/') => 'mail',
            str_contains($normalizedPath, '/Providers/') => 'provider',
            str_contains($normalizedPath, '/Console/Commands/') => 'command',
            default => 'other',
        };
    }

    private function inferDomainFromPath(string $relativePath): ?string
    {
        $segments = explode('/', str_replace('\\', '/', $relativePath));

        foreach ($segments as $index => $segment) {
            if (in_array($segment, ['Controllers', 'Requests', 'Actions', 'Policies', 'Queries', 'Services', 'Domains'], true)) {
                $next = $segments[$index + 1] ?? null;
                if ($next !== null && ! str_ends_with($next, '.php')) {
                    return $next;
                }
            }
        }

        return null;
    }

    private function inferDomainFromRoute(string $uri, ?string $routeName, ?string $controllerFqcn, ?string $routeFile): ?string
    {
        if ($controllerFqcn !== null && preg_match('/\\\\(Controllers|Domains)\\\\([^\\\\]+)\\\\/', $controllerFqcn, $matches)) {
            return $matches[2];
        }

        if ($routeFile !== null && preg_match('#^routes/([^/]+)\.php$#', $routeFile, $matches) && $matches[1] !== 'web') {
            return Str::studly($matches[1]);
        }

        if (is_string($routeName) && str_contains($routeName, '.')) {
            $prefix = explode('.', $routeName, 2)[0];
            if (in_array($prefix, ['login', 'register', 'logout', 'password', 'verification'], true)) {
                return 'Auth';
            }

            return Str::studly($prefix);
        }

        $trimmed = trim($uri, '/');
        if ($trimmed !== '') {
            return Str::studly(explode('/', $trimmed, 2)[0]);
        }

        return 'Web';
    }

    private function inferDomainFromTable(string $table): ?string
    {
        if (in_array($table, ['users', 'password_reset_tokens', 'sessions'], true)) {
            return 'Identity';
        }

        return null;
    }

    /**
     * @return list<string>
     */
    private function findPhpFiles(string $directory): array
    {
        if (! is_dir($directory)) {
            return [];
        }

        $files = [];
        $iterator = new RecursiveIteratorIterator(new RecursiveDirectoryIterator($directory));

        /** @var SplFileInfo $file */
        foreach ($iterator as $file) {
            if ($file->isFile() && $file->getExtension() === 'php') {
                $files[] = $file->getPathname();
            }
        }

        sort($files);

        return $files;
    }

    private function relativePath(string $absolutePath): string
    {
        $base = rtrim(str_replace('\\', '/', $this->projectRoot), '/').'/';
        $normalized = str_replace('\\', '/', $absolutePath);

        if (str_starts_with($normalized, $base)) {
            return substr($normalized, strlen($base));
        }

        return $normalized;
    }

    /**
     * @param  array<int|string, mixed>  $data
     */
    private function writeJsonFile(string $path, array $data): void
    {
        $json = json_encode($data, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES);
        if ($json === false) {
            throw new RuntimeException("Failed to encode JSON for {$path}");
        }

        file_put_contents($path, $json.PHP_EOL);
    }
}
