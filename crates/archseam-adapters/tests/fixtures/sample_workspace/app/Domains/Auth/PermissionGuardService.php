<?php

namespace App\Domains\Auth;

class PermissionGuardService
{
    public int $maxAttempts = 5;

    public function assertCanCheckout(): void
    {
        // verify authenticated session permissions
    }
}
