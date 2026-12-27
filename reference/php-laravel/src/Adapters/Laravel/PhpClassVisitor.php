<?php

namespace ArchLens\Adapters\Laravel;

use PhpParser\Node;
use PhpParser\Node\ComplexType;
use PhpParser\Node\Expr\Array_;
use PhpParser\Node\Expr\ClassConstFetch;
use PhpParser\Node\Expr\FuncCall;
use PhpParser\Node\Expr\Instanceof_;
use PhpParser\Node\Expr\MethodCall;
use PhpParser\Node\Expr\New_;
use PhpParser\Node\Expr\StaticCall;
use PhpParser\Node\Expr\Variable;
use PhpParser\Node\Identifier;
use PhpParser\Node\IntersectionType;
use PhpParser\Node\Name;
use PhpParser\Node\NullableType;
use PhpParser\Node\Scalar\String_;
use PhpParser\Node\Stmt\Catch_;
use PhpParser\Node\Stmt\Class_;
use PhpParser\Node\Stmt\ClassLike;
use PhpParser\Node\Stmt\ClassMethod;
use PhpParser\Node\Stmt\Enum_;
use PhpParser\Node\Stmt\Interface_;
use PhpParser\Node\Stmt\Property;
use PhpParser\Node\Stmt\Return_;
use PhpParser\Node\Stmt\Trait_;
use PhpParser\Node\Stmt\TraitUse;
use PhpParser\Node\Stmt\Use_;
use PhpParser\Node\UnionType;
use PhpParser\NodeVisitorAbstract;

class PhpClassVisitor extends NodeVisitorAbstract
{
    private const ELOQUENT_RELATIONS = [
        'hasOne',
        'hasMany',
        'belongsTo',
        'belongsToMany',
        'hasOneThrough',
        'hasManyThrough',
        'morphOne',
        'morphMany',
        'morphTo',
        'morphToMany',
        'morphedByMany',
    ];

    private const GATE_METHODS = ['authorize', 'allows', 'denies', 'any', 'none', 'check'];

    private const USER_CAN_METHODS = ['can', 'cannot', 'cant'];

    private const FACADE_ALIASES = [
        'DB' => 'Illuminate\Support\Facades\DB',
        'Gate' => 'Illuminate\Support\Facades\Gate',
        'Event' => 'Illuminate\Support\Facades\Event',
        'View' => 'Illuminate\Support\Facades\View',
        'Redirect' => 'Illuminate\Support\Facades\Redirect',
        'URL' => 'Illuminate\Support\Facades\URL',
        'Schema' => 'Illuminate\Support\Facades\Schema',
    ];

    /** @var list<array{fqcn: string, short_name: string, kind: string, line: int, extends: ?string, implements: list<string>, traits: list<string>, methods: list<string>, table: ?string, signals: array<string, mixed>}> */
    public array $classes = [];

    /** @var list<array{from_fqcn: ?string, to_fqcn: string, kind: string, label: ?string, line: int, from_method: ?string}> */
    public array $classReferences = [];

    /** @var list<array{from_fqcn: ?string, name: string, kind: string, line: int}> */
    public array $viewReferences = [];

    /** @var list<array{from_fqcn: ?string, route_name: string, line: int}> */
    public array $routeReferences = [];

    /** @var list<array{from_fqcn: string, to_fqcn: string, relation: string, method: ?string, line: int}> */
    public array $eloquentRelations = [];

    /** @var list<array{from_fqcn: string, model_fqcn: string, ability: string, line: int, from_method: ?string}> */
    public array $policyReferences = [];

    /** @var list<array{model_fqcn: string, policy_fqcn: string}> */
    public array $policyRegistrations = [];

    /** @var list<array{from_fqcn: string, event_fqcn: string, kind: string, label: ?string, line: int, from_method: ?string}> */
    public array $eventReferences = [];

    /** @var list<array{fqcn: string, line: int}> */
    private array $fileImports = [];

    /** @var array<string, string> */
    private array $currentMethodVarTypes = [];

    /** @var list<array{fqcn: string, index: int}> */
    private array $classStack = [];

    private int $anonymousClassDepth = 0;

    private ?string $currentClass = null;

    private ?int $currentClassIndex = null;

    private ?string $currentMethod = null;

    public function enterNode(Node $node): null
    {
        if ($node instanceof Use_) {
            foreach ($node->uses as $use) {
                $this->fileImports[] = [
                    'fqcn' => $use->name->toString(),
                    'line' => $use->getStartLine(),
                ];
            }

            return null;
        }

        if ($node instanceof ClassLike) {
            if ($node->namespacedName === null) {
                $this->anonymousClassDepth++;

                return null;
            }

            $fqcn = $node->namespacedName->toString();
            $kind = match (true) {
                $node instanceof Interface_ => 'interface',
                $node instanceof Trait_ => 'trait',
                $node instanceof Enum_ => 'enum',
                default => 'class',
            };

            $extends = null;
            $implements = [];

            if ($node instanceof Class_) {
                if ($node->extends !== null) {
                    $extends = $node->extends->toString();
                    $this->addClassRef($fqcn, $extends, 'extends', null, $node->extends->getStartLine());
                }

                foreach ($node->implements as $interface) {
                    $interfaceName = $interface->toString();
                    $implements[] = $interfaceName;
                    $this->addClassRef($fqcn, $interfaceName, 'implements', null, $interface->getStartLine());
                }
            } elseif ($node instanceof Interface_) {
                foreach ($node->extends as $parentInterface) {
                    $parentName = $parentInterface->toString();
                    $implements[] = $parentName;
                    $this->addClassRef($fqcn, $parentName, 'extends', null, $parentInterface->getStartLine());
                }
            } elseif ($node instanceof Enum_) {
                foreach ($node->implements as $interface) {
                    $interfaceName = $interface->toString();
                    $implements[] = $interfaceName;
                    $this->addClassRef($fqcn, $interfaceName, 'implements', null, $interface->getStartLine());
                }
            }

            $this->classes[] = [
                'fqcn' => $fqcn,
                'short_name' => $node->name?->toString() ?? $fqcn,
                'kind' => $kind,
                'line' => $node->getStartLine(),
                'extends' => $extends,
                'implements' => $implements,
                'traits' => [],
                'methods' => [],
                'table' => null,
                'signals' => [
                    'fillable' => [],
                    'hidden' => [],
                    'route_key_name' => null,
                    'has_booted' => false,
                    'uses_transaction' => false,
                    'uses_lock_for_update' => false,
                    'uses_after_commit' => false,
                ],
            ];

            $index = array_key_last($this->classes);
            $this->classStack[] = ['fqcn' => $fqcn, 'index' => $index];
            $this->currentClass = $fqcn;
            $this->currentClassIndex = $index;

            foreach ($node->attrGroups as $attrGroup) {
                foreach ($attrGroup->attrs as $attr) {
                    $attrName = $attr->name->toString();
                    if (str_ends_with($attrName, 'AsEventListener') && isset($attr->args[0])) {
                        $eventArg = $attr->args[0]->value;
                        if ($eventArg instanceof ClassConstFetch && $eventArg->class instanceof Name) {
                            $this->eventReferences[] = [
                                'from_fqcn' => $fqcn,
                                'event_fqcn' => ltrim($eventArg->class->toString(), '\\'),
                                'kind' => 'listens_to_event',
                                'label' => 'AsEventListener',
                                'line' => $attr->getStartLine(),
                                'from_method' => null,
                            ];
                        }
                    }
                }
            }

            foreach ($this->fileImports as $import) {
                $this->addClassRef($fqcn, $import['fqcn'], 'imports', null, $import['line']);
            }

            return null;
        }

        if ($node instanceof TraitUse && $this->anonymousClassDepth === 0 && $this->currentClass !== null && $this->currentClassIndex !== null) {
            foreach ($node->traits as $trait) {
                $traitName = $trait->toString();
                $this->classes[$this->currentClassIndex]['traits'][] = $traitName;
                $this->addClassRef($this->currentClass, $traitName, 'uses_trait', null, $trait->getStartLine());
            }

            return null;
        }

        if ($node instanceof Property && $this->anonymousClassDepth === 0 && $this->currentClass !== null) {
            $this->extractTypeReferences($node->type, $node->getStartLine());

            if ($this->currentClassIndex !== null) {
                foreach ($node->props as $prop) {
                    $propName = $prop->name->toString();
                    if ($propName === 'table' && $prop->default instanceof String_) {
                        $this->classes[$this->currentClassIndex]['table'] = $prop->default->value;
                    } elseif (($propName === 'fillable' || $propName === 'hidden') && $prop->default instanceof Array_) {
                        $values = [];
                        foreach ($prop->default->items as $item) {
                            if ($item !== null && $item->value instanceof String_) {
                                $values[] = $item->value->value;
                            }
                        }
                        $this->classes[$this->currentClassIndex]['signals'][$propName] = $values;
                    }
                }
            }

            return null;
        }

        if ($node instanceof ClassMethod && $this->anonymousClassDepth === 0 && $this->currentClass !== null) {
            $methodName = $node->name->toString();
            $this->currentMethod = $methodName;
            $this->currentMethodVarTypes = [];

            if ($this->currentClassIndex !== null) {
                $this->classes[$this->currentClassIndex]['methods'][] = $methodName;
                if ($methodName === 'booted' || $methodName === 'boot') {
                    $this->classes[$this->currentClassIndex]['signals']['has_booted'] = true;
                }
            }

            foreach ($node->params as $param) {
                $this->extractTypeReferences($param->type, $param->getStartLine());
                if ($param->var instanceof Variable && is_string($param->var->name) && $param->type instanceof Name) {
                    $this->currentMethodVarTypes[$param->var->name] = ltrim($param->type->toString(), '\\');
                }
            }
            $this->extractTypeReferences($node->returnType, $node->getStartLine());

            return null;
        }

        if (
            $node instanceof Return_
            && $this->currentClassIndex !== null
            && $this->currentMethod === 'getRouteKeyName'
            && $node->expr instanceof String_
        ) {
            $this->classes[$this->currentClassIndex]['signals']['route_key_name'] = $node->expr->value;
        }

        if ($node instanceof New_ && $node->class instanceof Name) {
            $this->addClassRef($this->currentClass, $node->class->toString(), 'instantiates', $this->currentMethod, $node->getStartLine());
        } elseif ($node instanceof StaticCall && $node->class instanceof Name) {
            $targetClass = $node->class->toString();
            $methodName = $node->name instanceof Identifier ? $node->name->toString() : null;
            $this->addClassRef($this->currentClass, $targetClass, 'static_call', $methodName, $node->getStartLine());

            $this->inspectStaticCallForLaravelPatterns($targetClass, $methodName, $node);
        } elseif ($node instanceof ClassConstFetch && $node->class instanceof Name) {
            $this->addClassRef($this->currentClass, $node->class->toString(), 'static_call', '::class', $node->getStartLine());
        } elseif ($node instanceof Instanceof_ && $node->class instanceof Name) {
            $targetFqcn = ltrim($node->class->toString(), '\\');
            $this->addClassRef($this->currentClass, $targetFqcn, 'type_hint', 'instanceof', $node->getStartLine());
            if ($node->expr instanceof Variable && is_string($node->expr->name)) {
                $this->currentMethodVarTypes[$node->expr->name] = $targetFqcn;
            }
        } elseif ($node instanceof Catch_) {
            foreach ($node->types as $type) {
                $this->addClassRef($this->currentClass, $type->toString(), 'type_hint', 'catch', $type->getStartLine());
            }
        } elseif ($node instanceof FuncCall && $node->name instanceof Name) {
            $this->inspectFunctionCallForLaravelPatterns($node->name->toString(), $node);
        } elseif ($node instanceof MethodCall && $node->name instanceof Identifier) {
            $this->inspectMethodCallForEloquentRelation($node);
            $this->inspectMethodCallForLaravelPatterns($node);
        }

        return null;
    }

    public function leaveNode(Node $node): null
    {
        if ($node instanceof ClassMethod && $this->anonymousClassDepth === 0) {
            $this->currentMethod = null;
            $this->currentMethodVarTypes = [];
        } elseif ($node instanceof ClassLike) {
            if ($this->anonymousClassDepth > 0) {
                $this->anonymousClassDepth--;
            } else {
                array_pop($this->classStack);
                $top = $this->classStack === [] ? null : $this->classStack[array_key_last($this->classStack)];
                $this->currentClass = $top['fqcn'] ?? null;
                $this->currentClassIndex = $top['index'] ?? null;
            }
        }

        return null;
    }

    private function extractTypeReferences(Node|ComplexType|Name|Identifier|null $type, int $line): void
    {
        if ($type === null || $type instanceof Identifier) {
            return;
        }

        if ($type instanceof Name) {
            $this->addClassRef($this->currentClass, $type->toString(), 'type_hint', $this->currentMethod, $line);

            return;
        }

        if ($type instanceof NullableType) {
            $this->extractTypeReferences($type->type, $line);

            return;
        }

        if ($type instanceof UnionType || $type instanceof IntersectionType) {
            foreach ($type->types as $subType) {
                $this->extractTypeReferences($subType, $line);
            }
        }
    }

    private function inspectStaticCallForLaravelPatterns(string $targetClass, ?string $methodName, StaticCall $node): void
    {
        $normalizedTarget = ltrim($targetClass, '\\');
        $normalizedTarget = self::FACADE_ALIASES[$normalizedTarget] ?? $normalizedTarget;

        if ($this->currentClassIndex !== null && $normalizedTarget === 'Illuminate\Support\Facades\DB') {
            if ($methodName === 'transaction') {
                $this->classes[$this->currentClassIndex]['signals']['uses_transaction'] = true;
            } elseif ($methodName === 'afterCommit') {
                $this->classes[$this->currentClassIndex]['signals']['uses_after_commit'] = true;
            }
        }

        if ($this->currentClass !== null && $methodName === 'dispatch' && str_contains($normalizedTarget, '\\Events\\')) {
            $this->eventReferences[] = [
                'from_fqcn' => $this->currentClass,
                'event_fqcn' => $normalizedTarget,
                'kind' => 'dispatches_event',
                'label' => 'dispatch',
                'line' => $node->getStartLine(),
                'from_method' => $this->currentMethod,
            ];
        }

        if ($normalizedTarget === 'Illuminate\Support\Facades\Gate') {
            if ($methodName === 'policy') {
                $modelArg = $node->args[0]->value ?? null;
                $policyArg = $node->args[1]->value ?? null;
                if (
                    $modelArg instanceof ClassConstFetch && $modelArg->class instanceof Name
                    && $policyArg instanceof ClassConstFetch && $policyArg->class instanceof Name
                ) {
                    $this->policyRegistrations[] = [
                        'model_fqcn' => ltrim($modelArg->class->toString(), '\\'),
                        'policy_fqcn' => ltrim($policyArg->class->toString(), '\\'),
                    ];
                }

                return;
            }

            if ($this->currentClass !== null && $methodName !== null && in_array($methodName, self::GATE_METHODS, true)) {
                $abilityArg = $node->args[0]->value ?? null;
                $targetArg = $node->args[1]->value ?? null;
                $modelFqcn = $this->resolveArgType($targetArg);
                if ($abilityArg instanceof String_ && $modelFqcn !== null) {
                    $this->policyReferences[] = [
                        'from_fqcn' => $this->currentClass,
                        'model_fqcn' => $modelFqcn,
                        'ability' => $abilityArg->value,
                        'line' => $node->getStartLine(),
                        'from_method' => $this->currentMethod,
                    ];
                }

                return;
            }
        }

        if ($normalizedTarget === 'Illuminate\Support\Facades\Event') {
            if ($methodName === 'listen' && $this->currentClass !== null) {
                $eventArg = $node->args[0]->value ?? null;
                $listenerArg = $node->args[1]->value ?? null;
                if (
                    $eventArg instanceof ClassConstFetch && $eventArg->class instanceof Name
                    && $listenerArg instanceof ClassConstFetch && $listenerArg->class instanceof Name
                ) {
                    $this->eventReferences[] = [
                        'from_fqcn' => ltrim($listenerArg->class->toString(), '\\'),
                        'event_fqcn' => ltrim($eventArg->class->toString(), '\\'),
                        'kind' => 'listens_to_event',
                        'label' => 'Event::listen',
                        'line' => $node->getStartLine(),
                        'from_method' => $this->currentMethod,
                    ];
                }

                return;
            }

            if ($methodName === 'dispatch' && $this->currentClass !== null) {
                $eventArg = $node->args[0]->value ?? null;
                if ($eventArg instanceof New_ && $eventArg->class instanceof Name) {
                    $this->eventReferences[] = [
                        'from_fqcn' => $this->currentClass,
                        'event_fqcn' => ltrim($eventArg->class->toString(), '\\'),
                        'kind' => 'dispatches_event',
                        'label' => 'Event::dispatch',
                        'line' => $node->getStartLine(),
                        'from_method' => $this->currentMethod,
                    ];
                }

                return;
            }
        }

        $firstArg = $node->args[0]->value ?? null;
        if (! $firstArg instanceof String_) {
            return;
        }

        if ($normalizedTarget === 'Inertia\Inertia' && $methodName === 'render') {
            $this->viewReferences[] = [
                'from_fqcn' => $this->currentClass,
                'name' => $firstArg->value,
                'kind' => 'renders_page',
                'line' => $node->getStartLine(),
            ];

            return;
        }

        if ($normalizedTarget === 'Illuminate\Support\Facades\View' && in_array($methodName, ['make', 'first'], true)) {
            $this->viewReferences[] = [
                'from_fqcn' => $this->currentClass,
                'name' => $firstArg->value,
                'kind' => 'renders_view',
                'line' => $node->getStartLine(),
            ];

            return;
        }

        if (
            in_array($normalizedTarget, ['Illuminate\Support\Facades\Redirect', 'Illuminate\Support\Facades\URL'], true)
            && $methodName === 'route'
        ) {
            $this->routeReferences[] = [
                'from_fqcn' => $this->currentClass,
                'route_name' => $firstArg->value,
                'line' => $node->getStartLine(),
            ];
        }
    }

    private function inspectFunctionCallForLaravelPatterns(string $funcName, FuncCall $node): void
    {
        $shortFunc = ltrim(str_contains($funcName, '\\') ? substr($funcName, strrpos($funcName, '\\') + 1) : $funcName, '\\');
        $firstArg = $node->args[0]->value ?? null;

        if ($shortFunc === 'event' && $this->currentClass !== null && $firstArg instanceof New_ && $firstArg->class instanceof Name) {
            $this->eventReferences[] = [
                'from_fqcn' => $this->currentClass,
                'event_fqcn' => ltrim($firstArg->class->toString(), '\\'),
                'kind' => 'dispatches_event',
                'label' => 'event()',
                'line' => $node->getStartLine(),
                'from_method' => $this->currentMethod,
            ];

            return;
        }

        if (! $firstArg instanceof String_) {
            return;
        }

        if ($shortFunc === 'inertia') {
            $this->viewReferences[] = [
                'from_fqcn' => $this->currentClass,
                'name' => $firstArg->value,
                'kind' => 'renders_page',
                'line' => $node->getStartLine(),
            ];
        } elseif ($shortFunc === 'view') {
            $this->viewReferences[] = [
                'from_fqcn' => $this->currentClass,
                'name' => $firstArg->value,
                'kind' => 'renders_view',
                'line' => $node->getStartLine(),
            ];
        } elseif (in_array($shortFunc, ['route', 'to_route'], true)) {
            $this->routeReferences[] = [
                'from_fqcn' => $this->currentClass,
                'route_name' => $firstArg->value,
                'line' => $node->getStartLine(),
            ];
        }
    }

    private function inspectMethodCallForLaravelPatterns(MethodCall $node): void
    {
        if ($this->currentClass === null || ! ($node->name instanceof Identifier)) {
            return;
        }

        $methodName = $node->name->toString();

        if ($methodName === 'lockForUpdate' && $this->currentClassIndex !== null) {
            $this->classes[$this->currentClassIndex]['signals']['uses_lock_for_update'] = true;

            return;
        }

        if (in_array($methodName, self::USER_CAN_METHODS, true)) {
            $abilityArg = $node->args[0]->value ?? null;
            $targetArg = $node->args[1]->value ?? null;
            $modelFqcn = $this->resolveArgType($targetArg);
            if ($abilityArg instanceof String_ && $modelFqcn !== null) {
                $this->policyReferences[] = [
                    'from_fqcn' => $this->currentClass,
                    'model_fqcn' => $modelFqcn,
                    'ability' => $abilityArg->value,
                    'line' => $node->getStartLine(),
                    'from_method' => $this->currentMethod,
                ];
            }
        }
    }

    private function resolveArgType(?Node $arg): ?string
    {
        if ($arg instanceof ClassConstFetch && $arg->class instanceof Name) {
            return ltrim($arg->class->toString(), '\\');
        }

        if ($arg instanceof Variable && is_string($arg->name)) {
            return $this->currentMethodVarTypes[$arg->name] ?? null;
        }

        return null;
    }

    private function inspectMethodCallForEloquentRelation(MethodCall $node): void
    {
        if ($this->currentClass === null) {
            return;
        }

        if (! ($node->var instanceof Variable && $node->var->name === 'this')) {
            return;
        }

        $methodName = $node->name instanceof Identifier ? $node->name->toString() : null;
        if ($methodName === null || ! in_array($methodName, self::ELOQUENT_RELATIONS, true)) {
            return;
        }

        $firstArg = $node->args[0]->value ?? null;
        $relatedFqcn = null;

        if ($firstArg instanceof ClassConstFetch && $firstArg->class instanceof Name) {
            $relatedFqcn = $firstArg->class->toString();
        } elseif ($firstArg instanceof String_) {
            $relatedFqcn = ltrim($firstArg->value, '\\');
        }

        if ($relatedFqcn === null || in_array(strtolower($relatedFqcn), ['self', 'static', 'parent'], true)) {
            return;
        }

        $this->eloquentRelations[] = [
            'from_fqcn' => $this->currentClass,
            'to_fqcn' => $relatedFqcn,
            'relation' => $methodName,
            'method' => $this->currentMethod,
            'line' => $node->getStartLine(),
        ];
    }

    private function addClassRef(?string $fromFqcn, string $toFqcn, string $kind, ?string $label, int $line): void
    {
        $normalized = ltrim($toFqcn, '\\');
        if (in_array(strtolower($normalized), ['self', 'static', 'parent', 'string', 'int', 'float', 'bool', 'array', 'object', 'mixed', 'void', 'never', 'null', 'false', 'true', 'callable', 'iterable'], true)) {
            return;
        }

        $this->classReferences[] = [
            'from_fqcn' => $fromFqcn,
            'to_fqcn' => $normalized,
            'kind' => $kind,
            'label' => $label,
            'line' => $line,
            'from_method' => $this->currentMethod,
        ];
    }
}
