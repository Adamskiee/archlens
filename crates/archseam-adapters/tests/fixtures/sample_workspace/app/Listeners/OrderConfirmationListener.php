<?php

namespace App\Listeners;

use App\Events\OrderPlaced;
use App\Jobs\SendReceiptEmailJob;

class OrderConfirmationListener
{
    public function handle(OrderPlaced $event): void
    {
        SendReceiptEmailJob::dispatch($event->order);
    }
}
