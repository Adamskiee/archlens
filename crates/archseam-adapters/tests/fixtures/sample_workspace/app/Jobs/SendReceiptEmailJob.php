<?php

namespace App\Jobs;

use App\Models\Order;

class SendReceiptEmailJob
{
    public function __construct(
        public Order $order,
    ) {}

    public function handle(): void
    {
        // send email receipt
    }
}
