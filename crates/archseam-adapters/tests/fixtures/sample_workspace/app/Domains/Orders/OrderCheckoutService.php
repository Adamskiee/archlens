<?php

namespace App\Domains\Orders;

use App\Domains\Billing\PaymentChargeService;
use App\Domains\Inventory\StockReservationService;
use App\Events\OrderPlaced;
use App\Jobs\DispatchOrderFulfillmentJob;
use App\Models\Order;
use Illuminate\Support\Facades\DB;

final class OrderCheckoutService
{
    public function __construct(
        private PaymentChargeService $payments,
        private StockReservationService $stock,
    ) {}

    public function placeOrder(Order $order): Order
    {
        return DB::transaction(function () use ($order) {
            $this->stock->reserve($order);
            $order = Order::query()->lockForUpdate()->findOrFail($order->id);
            $this->payments->authorize($order);

            DB::afterCommit(fn () => DispatchOrderFulfillmentJob::dispatch($order));
            OrderPlaced::dispatch($order);

            return $order;
        });
    }

    public function cancelOrder(Order $order): void
    {
        $this->stock->release($order);
    }
}
