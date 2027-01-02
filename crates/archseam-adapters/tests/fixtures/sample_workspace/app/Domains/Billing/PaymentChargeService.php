<?php

namespace App\Domains\Billing;

use App\Models\Order;
use App\Models\Payment;
use Illuminate\Support\Facades\DB;

class PaymentChargeService
{
    public function __construct(
        private LedgerService $ledger,
    ) {}

    public function authorize(Order $order): Payment
    {
        return DB::transaction(function () use ($order) {
            return Payment::query()->lockForUpdate()->findOrFail($order->id);
        });
    }

    public function capture(Payment $payment): void
    {
        $this->ledger->recordEntry($payment);
    }
}
