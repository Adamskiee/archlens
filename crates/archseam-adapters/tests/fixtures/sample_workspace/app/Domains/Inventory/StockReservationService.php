<?php

namespace App\Domains\Inventory;

use App\Events\StockReserved;
use App\Models\Order;
use App\Models\StockItem;
use Illuminate\Support\Facades\DB;

class StockReservationService
{
    public int $ttlSeconds = 900;

    public function reserve(Order $order): void
    {
        DB::transaction(function () use ($order) {
            StockItem::query()->lockForUpdate()->findOrFail($order->id);
            DB::afterCommit(fn () => StockReserved::dispatch($order));
        });
    }

    public function release(Order $order): void
    {
        StockItem::query()->findOrFail($order->id);
    }
}
