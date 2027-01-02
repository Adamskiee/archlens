<?php

namespace App\Http\Controllers;

use App\Domains\Auth\PermissionGuardService;
use App\Domains\Orders\OrderCheckoutService;
use App\Models\Order;

class OrderController
{
    public function __construct(
        private OrderCheckoutService $checkout,
        private PermissionGuardService $guard,
    ) {}

    public function store(Order $order): void
    {
        $this->guard->assertCanCheckout();
        $this->checkout->placeOrder($order);
    }

    public function cancel(Order $order): void
    {
        $this->checkout->cancelOrder($order);
    }
}
