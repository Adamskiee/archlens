<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;

class Order extends Model
{
    protected $fillable = ['customer_id', 'total_cents', 'status'];

    protected static function booted(): void
    {
        static::created(function (Order $order): void {
            // lifecycle hook
        });
    }

    public function items(): array
    {
        return [];
    }
}
