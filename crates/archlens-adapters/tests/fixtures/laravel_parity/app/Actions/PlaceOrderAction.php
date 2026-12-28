<?php

declare(strict_types=1);

namespace App\Actions;

use App\Events\OrderPlaced;
use App\Models\Order;
use App\Policies\OrderPolicy;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Gate;

class PlaceOrderAction
{
    public function execute(Order $order): void
    {
        Gate::policy(Order::class, OrderPolicy::class);
        Gate::authorize('update', $order);

        DB::transaction(function () use ($order): void {
            Order::whereKey($order->id)->lockForUpdate()->firstOrFail();
            DB::afterCommit(static fn () => OrderPlaced::dispatch($order));
        });
    }
}
