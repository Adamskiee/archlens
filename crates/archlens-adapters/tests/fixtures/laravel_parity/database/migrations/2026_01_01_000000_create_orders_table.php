<?php

declare(strict_types=1);

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration {
    public function up(): void
    {
        Schema::create('customer_orders', function (Blueprint $table): void {
            $table->id();
            $table->after('id', function (Blueprint $table): void {
                $table->string('public_id');
            });
            $table->foreignId('user_id')->constrained('users');
            $table->foreign('account_id')->references('id')->on('accounts');
        });
    }
};
