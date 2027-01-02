<?php

namespace App\Domains\Billing;

use App\Models\Payment;

class LedgerService
{
    public string $ledgerName = 'primary';

    public function recordEntry(Payment $payment): void
    {
        // record immutable ledger entry
    }
}
