<?php

namespace ArchLens\Adapters\Laravel;

use Illuminate\Support\Str;
use PhpParser\Node;
use PhpParser\Node\Expr\ClassConstFetch;
use PhpParser\Node\Expr\Closure;
use PhpParser\Node\Expr\MethodCall;
use PhpParser\Node\Expr\StaticCall;
use PhpParser\Node\Identifier;
use PhpParser\Node\Name;
use PhpParser\Node\Scalar\String_;
use PhpParser\NodeVisitorAbstract;

class MigrationVisitor extends NodeVisitorAbstract
{
    /** @var array<string, array{name: string, line: int, operation: string}> */
    public array $tables = [];

    /**
     * @var list<array{
     *     from_table: string,
     *     to_table: string,
     *     column: string,
     *     confidence: string,
     *     line: int,
     * }>
     */
    public array $foreignKeys = [];

    /** @var list<array{table: string, closure_id: int}> */
    private array $tableStack = [];

    public function enterNode(Node $node): null
    {
        if ($node instanceof StaticCall && $node->class instanceof Name && $node->name instanceof Identifier) {
            $className = $node->class->toString();
            $method = $node->name->toString();

            if (
                ($className === 'Illuminate\Support\Facades\Schema' || str_ends_with($className, '\Schema') || $className === 'Schema')
                && in_array($method, ['create', 'table'], true)
            ) {
                $firstArg = $node->args[0]->value ?? null;
                if ($firstArg instanceof String_) {
                    $tableName = $firstArg->value;
                    if (! isset($this->tables[$tableName])) {
                        $this->tables[$tableName] = [
                            'name' => $tableName,
                            'line' => $node->getStartLine(),
                            'operation' => $method,
                        ];
                    }

                    $secondArg = $node->args[1]->value ?? null;
                    if ($secondArg instanceof Closure) {
                        $this->tableStack[] = [
                            'table' => $tableName,
                            'closure_id' => spl_object_id($secondArg),
                        ];
                    }
                }
            }
        }

        if ($node instanceof MethodCall && $this->currentTable() !== null) {
            $this->inspectBlueprintCall($node, $this->currentTable());
        }

        return null;
    }

    public function leaveNode(Node $node): null
    {
        if ($node instanceof Closure && $this->tableStack !== []) {
            $top = $this->tableStack[array_key_last($this->tableStack)];
            if ($top['closure_id'] === spl_object_id($node)) {
                array_pop($this->tableStack);
            }
        }

        return null;
    }

    private function currentTable(): ?string
    {
        if ($this->tableStack === []) {
            return null;
        }

        return $this->tableStack[array_key_last($this->tableStack)]['table'];
    }

    private function inspectBlueprintCall(MethodCall $node, string $table): void
    {
        if (! $node->name instanceof Identifier) {
            return;
        }

        $chain = $this->flattenMethodChain($node);
        $methods = array_column($chain, 'name');

        if (in_array('foreign', $methods, true) && in_array('on', $methods, true)) {
            $foreignCall = $this->findInChain($chain, 'foreign');
            $onCall = $this->findInChain($chain, 'on');
            $column = $this->firstStringArg($foreignCall);
            $targetTable = $this->firstStringArg($onCall);

            if ($column !== null && $targetTable !== null) {
                $this->recordForeignKey($table, $targetTable, $column, 'detected', $node->getStartLine());
            }

            return;
        }

        if (in_array('foreignId', $methods, true) || in_array('foreignUuid', $methods, true) || in_array('foreignUlid', $methods, true)) {
            $colCall = $this->findInChain($chain, 'foreignId')
                ?? $this->findInChain($chain, 'foreignUuid')
                ?? $this->findInChain($chain, 'foreignUlid');

            $column = $this->firstStringArg($colCall);
            if ($column === null) {
                return;
            }

            $constrainedCall = $this->findInChain($chain, 'constrained');
            if ($constrainedCall !== null) {
                $explicitTable = $this->firstStringArg($constrainedCall);
                $targetTable = $explicitTable ?? $this->inferTableFromColumn($column);
                if ($targetTable !== null) {
                    $this->recordForeignKey($table, $targetTable, $column, 'detected', $node->getStartLine());
                }

                return;
            }

            $inferredTable = $this->inferTableFromColumn($column);
            if ($inferredTable !== null) {
                $this->recordForeignKey($table, $inferredTable, $column, 'inferred', $node->getStartLine());
            }

            return;
        }

        if (in_array('foreignIdFor', $methods, true)) {
            $forCall = $this->findInChain($chain, 'foreignIdFor');
            $firstArg = $forCall['node']->args[0]->value ?? null;
            if ($firstArg instanceof ClassConstFetch && $firstArg->class instanceof Name) {
                $shortModel = class_basename($firstArg->class->toString());
                $targetTable = Str::snake(Str::pluralStudly($shortModel));
                $column = Str::snake($shortModel).'_id';
                $confidence = in_array('constrained', $methods, true) ? 'detected' : 'inferred';
                $this->recordForeignKey($table, $targetTable, $column, $confidence, $node->getStartLine());
            }
        }
    }

    /**
     * @return list<array{name: string, node: MethodCall}>
     */
    private function flattenMethodChain(MethodCall $node): array
    {
        $chain = [];
        $current = $node;

        while ($current instanceof MethodCall) {
            if ($current->name instanceof Identifier) {
                $chain[] = [
                    'name' => $current->name->toString(),
                    'node' => $current,
                ];
            }
            $current = $current->var;
        }

        return array_reverse($chain);
    }

    /**
     * @param  list<array{name: string, node: MethodCall}>  $chain
     * @return ?array{name: string, node: MethodCall}
     */
    private function findInChain(array $chain, string $name): ?array
    {
        foreach ($chain as $item) {
            if ($item['name'] === $name) {
                return $item;
            }
        }

        return null;
    }

    /**
     * @param  ?array{name: string, node: MethodCall}  $item
     */
    private function firstStringArg(?array $item): ?string
    {
        if ($item === null) {
            return null;
        }

        $arg = $item['node']->args[0]->value ?? null;

        return $arg instanceof String_ ? $arg->value : null;
    }

    private function inferTableFromColumn(string $column): ?string
    {
        if (! str_ends_with($column, '_id')) {
            return null;
        }

        $singular = substr($column, 0, -3);
        if ($singular === '') {
            return null;
        }

        return Str::plural($singular);
    }

    private function recordForeignKey(string $fromTable, string $toTable, string $column, string $confidence, int $line): void
    {
        foreach ($this->foreignKeys as $index => $existing) {
            if ($existing['from_table'] === $fromTable && $existing['column'] === $column) {
                if ($existing['confidence'] === 'inferred' && $confidence === 'detected') {
                    $this->foreignKeys[$index] = [
                        'from_table' => $fromTable,
                        'to_table' => $toTable,
                        'column' => $column,
                        'confidence' => $confidence,
                        'line' => $line,
                    ];
                }

                return;
            }
        }

        $this->foreignKeys[] = [
            'from_table' => $fromTable,
            'to_table' => $toTable,
            'column' => $column,
            'confidence' => $confidence,
            'line' => $line,
        ];
    }
}
