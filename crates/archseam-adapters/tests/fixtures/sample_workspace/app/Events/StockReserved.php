<?php

namespace App\Events;

use App\Models\Order;

class StockReserved
{
    public function __construct(
        public Order $order,
    ) {}
}
