<?php

namespace App\Http\Middleware;

use App\Domains\Auth\PermissionGuardService;

class VerifySessionMiddleware
{
    public function __construct(
        private PermissionGuardService $guard,
    ) {}

    public function handle(): void
    {
        $this->guard->assertCanCheckout();
    }
}
