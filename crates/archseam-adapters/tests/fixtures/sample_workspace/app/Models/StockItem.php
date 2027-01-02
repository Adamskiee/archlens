<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;

class StockItem extends Model
{
    protected $fillable = ['sku', 'available_qty'];

    public function decrementAvailable(int $qty): void {}
}
