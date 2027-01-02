<?php

namespace App\Jobs;

use App\Domains\Inventory\StockReservationService;
use App\Models\Order;
use Illuminate\Support\Facades\DB;

class DispatchOrderFulfillmentJob
{
    public function __construct(
        public Order $order,
    ) {}

    public function handle(StockReservationService $stock): void
    {
        DB::transaction(function () use ($stock) {
            $stock->reserve($this->order);
        });
    }
}
