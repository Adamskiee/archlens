<?php

declare(strict_types=1);

namespace Illuminate\Support {
    if (! class_exists(Str::class)) {
        class Str
        {
            public static function studly(string $value): string
            {
                return str_replace(' ', '', ucwords(str_replace(['-', '_'], ' ', $value)));
            }

            public static function plural(string $value): string
            {
                return str_ends_with($value, 's') ? $value : $value.'s';
            }

            public static function snake(string $value, string $delimiter = '_'): string
            {
                $value = preg_replace('/\s+/u', '', ucwords($value)) ?? $value;

                return strtolower(preg_replace('/(.)(?=[A-Z])/u', '$1'.$delimiter, $value) ?? $value);
            }

            public static function pluralStudly(string $value): string
            {
                return self::plural($value);
            }
        }
    }
}

namespace Illuminate\Routing {

if (! class_exists(Route::class)) {
    class Route
    {
        /**
         * @param  list<string>  $methods
         * @param  list<string>  $middleware
         */
        public function __construct(
            private readonly array $methods,
            private readonly string $uri,
            private readonly ?string $domain = null,
            private readonly ?string $name = null,
            private readonly string $actionName = 'Closure',
            private readonly array $middleware = [],
            private readonly bool $scopedBindings = false,
        ) {}

        /** @return list<string> */
        public function methods(): array
        {
            return $this->methods;
        }

        public function uri(): string
        {
            return $this->uri;
        }

        public function getDomain(): ?string
        {
            return $this->domain;
        }

        public function getName(): ?string
        {
            return $this->name;
        }

        public function getActionName(): string
        {
            return $this->actionName;
        }

        /** @return array<string, mixed> */
        public function getAction(): array
        {
            return ['uses' => $this->actionName];
        }

        /** @return list<string> */
        public function gatherMiddleware(): array
        {
            return $this->middleware;
        }

        public function enforcesScopedBindings(): bool
        {
            return $this->scopedBindings;
        }
    }
}

if (! class_exists(RouteCollection::class)) {
    class RouteCollection
    {
        /** @param  list<Route>  $routes */
        public function __construct(private readonly array $routes = []) {}

        /** @return list<Route> */
        public function getRoutes(): array
        {
            return $this->routes;
        }
    }
}

if (! class_exists(Router::class)) {
    class Router
    {
        public function __construct(private readonly RouteCollection $routes = new RouteCollection) {}

        public function getRoutes(): RouteCollection
        {
            return $this->routes;
        }
    }
}
}
