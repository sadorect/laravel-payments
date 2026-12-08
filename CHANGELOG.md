# Changelog

## 0.1.0 (2026-12-08)

- `Payments` client over `laravel-paystack` 0.2 and `laravel-flutterwave` 0.1, each behind its feature: `checkout`, `verify`, `verify_payment` and `refund` by your own reference.
- Both gateways are default features; `default-features = false` builds one.
- `PaymentsServiceProvider`, with `PAYMENTS_GATEWAY` and `PAYMENTS_CALLBACK_URL`, checked at startup.
- `PaymentSucceeded`, `PaymentFailed` and `RefundUpdated`, dispatched from the gateways' verified webhook events.
- Gateway-neutral `Money`, `Currency`, `Payment`, `Refund`, `PaymentStatus`, `RefundStatus` and `PaymentsError` with HTTP statuses.
