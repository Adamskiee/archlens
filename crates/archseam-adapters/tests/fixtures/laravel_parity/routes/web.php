<?php

declare(strict_types=1);

use App\Http\Controllers\Admin\OrderController as AdminOrderController;
use App\Http\Controllers\OrderController;
use Illuminate\Support\Facades\Route;

Route::middleware('web')->group(function (): void {
    Route::get('/orders', [OrderController::class, 'index']);
    Route::post('/orders', [OrderController::class, 'store'])->middleware('auth');
    Route::get('/orders/{order}', [OrderController::class, 'show'])
        ->middleware('auth')
        ->scopeBindings();
});

Route::domain('admin.example.com')->group(function (): void {
    Route::get('/dashboard', [AdminOrderController::class, 'index']);
});

Route::domain('app.example.com')->group(function (): void {
    Route::get('/dashboard', [OrderController::class, 'index']);
});
