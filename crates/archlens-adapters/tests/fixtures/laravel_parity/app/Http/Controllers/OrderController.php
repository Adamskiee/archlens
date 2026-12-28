<?php

declare(strict_types=1);

namespace App\Http\Controllers;

use App\Actions\PlaceOrderAction;
use App\Models\Order;
use App\Models\User;

class OrderController
{
    public function index(): void {}

    public function store(Order $order, PlaceOrderAction $placeOrderAction): void
    {
        $placeOrderAction->execute($order);
    }

    public function show(User $user, Order $order): void
    {
        if (! $user->can('view', $order)) {
            return;
        }
    }
}
