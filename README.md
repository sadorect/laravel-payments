# laravel-payments

One payments API for [Laravel Rust](https://github.com/laravel/rust-framework) over
[Paystack](https://crates.io/crates/laravel-paystack) and
[Flutterwave](https://crates.io/crates/laravel-flutterwave). Start a checkout, verify it, refund it
and react to payment webhooks the same way on either gateway, and switch gateways with one
setting.

It's a thin layer: each gateway crate keeps its own keys, webhook route, signature checks and
replay protection. This crate adds a shared `Money`, `Payment`, `Refund` and error type, a
`Payments` client, and gateway-neutral events.

## Install

```toml
[dependencies]
laravel-payments = "0.1"
```

Both gateways are on by default. To build only one, turn the defaults off and name it:

```toml
laravel-payments = { version = "0.1", default-features = false, features = ["paystack"] }
```

A build with neither gateway is a compile error, because it couldn't do anything.

Register each gateway's provider and this crate's, in `src/app.rs`:

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(laravel_payments::laravel_paystack::PaystackServiceProvider);
        providers.add(laravel_payments::laravel_flutterwave::FlutterwaveServiceProvider);
        providers.add(laravel_payments::PaymentsServiceProvider);
    })
```

## Configure

```dotenv
# Which gateway a checkout uses unless it picks one. Required when both are enabled.
PAYMENTS_GATEWAY=paystack
# Where customers return after checkout. Flutterwave requires one.
PAYMENTS_CALLBACK_URL=https://shop.example.com/payments/callback

# Each gateway's own settings: see laravel-paystack's and laravel-flutterwave's READMEs.
PAYSTACK_SECRET_KEY=sk_test_...
PAYSTACK_WEBHOOK_SECRET=whsec_...
FLUTTERWAVE_SECRET_KEY=FLWSECK_TEST-...
FLUTTERWAVE_WEBHOOK_HASH=...
```

The application refuses to start if `PAYMENTS_GATEWAY` names a gateway that isn't enabled, if the
callback URL isn't absolute, or if an enabled gateway's provider isn't registered.

## Checkout

```rust
use laravel_payments::{Checkout, Currency, Gateway, Money, Payments};

async fn pay(payments: Inject<Payments>, order: Order) -> laravel::Result<Redirect> {
    let session = payments
        .checkout(
            Checkout::new(&order.reference, &order.email, order.total())
                .via(Gateway::Flutterwave) // optional: otherwise PAYMENTS_GATEWAY
                .metadata(json!({ "order_id": order.id })),
        )
        .await?;

    // Store the gateway with the order: verifying and refunding need it.
    order.update_gateway(session.gateway).await?;
    Ok(Redirect::to(&session.url))
}
```

The reference is yours: unique per payment and tied to the order. It must be 1 to 100 ASCII
letters, digits, `-`, `.`, `=` or `_`, the rules both gateways share.

## Verify

The customer's redirect back can be forged. Before fulfilling, verify on your server with the
gateway, reference and price **from your own database**:

```rust
let payment = payments
    .verify_payment(order.gateway, &order.reference, order.total())
    .await?; // 402 if unpaid, underpaid or in another currency
```

`verify` returns the payment whatever its state, for status pages.

## Refunds

```rust
use laravel_payments::RefundRequest;

payments.refund(order.gateway, RefundRequest::full(&order.reference)).await?;
payments
    .refund(order.gateway, RefundRequest::partial(&order.reference, amount).reason("Out of stock"))
    .await?;
```

Both gateways refund by your reference. Each gateway crate checks the payment first and refuses
to refund an unpaid payment, more than was paid, or another currency.

## Events

Each gateway crate checks its webhooks (Paystack's HMAC signature, Flutterwave's hash plus an API
confirmation) and dispatches its own events. This crate turns them into:

| Event | From |
| --- | --- |
| `PaymentSucceeded { gateway, payment, verified }` | Paystack `ChargeSucceeded`, Flutterwave `ChargeSucceeded` |
| `PaymentFailed { gateway, payment }` | Flutterwave `ChargeFailed` |
| `RefundUpdated { gateway, refund }` | Paystack `RefundUpdated` |

```rust
async fn fulfil_order(event: Event<PaymentSucceeded>) -> laravel::Result<()> {
    let order = Order::find_by_reference(&event.payment.reference).await?;
    event.payment.ensure_paid(order.total())?; // the event doesn't know your price
    order.mark_paid().await
}
```

If a listener fails, the gateway's webhook route answers `500` and forgets the event, so the
gateway retries it. Make fulfilment idempotent: the callback and the webhook may both arrive.

## Errors

`PaymentsError` maps each gateway's errors to one type with HTTP statuses, so a handler can use
`?`: `422` invalid input, `402` not paid or wrong amount, `404` unknown payment, `502` gateway
rejected the request, `503` gateway unreachable, `500` misconfiguration.

## Everything else

Transfers, splits, subscriptions, saved cards and inline checkout differ too much between
gateways to share one API without hiding important rules. Use the gateway clients directly:

```rust
let paystack = payments.paystack()?;
let flutterwave = payments.flutterwave()?;
```

Both gateway crates are re-exported as `laravel_payments::laravel_paystack` and
`laravel_payments::laravel_flutterwave`, so their versions always match this crate's.

## Money

`Money` stores integer subunits (kobo, cents) with the currency, never floats. `Money::major(5000,
Currency::Ngn)` and `Money::parse_major("100.50", Currency::Ngn)` build amounts. Converting to a
gateway fails with `UnsupportedCurrency` before any request when the gateway doesn't charge in
the currency (Paystack: NGN, GHS, KES, ZAR, USD; Flutterwave: those plus EUR, GBP, TZS, EGP, ZMW,
MWK, UGX, RWF, XAF, XOF).

## License

MIT

## Demo

`demo/` is a small app that pays, verifies and refunds on both gateways with your test keys:

```shell
cd demo && cp .env.example .env   # fill in both gateways' test keys
cargo run -- key:generate && cargo run -- migrate && cargo run
```

Expose it on a public https address, set `APP_URL` and `PAYMENTS_CALLBACK_URL` to it, and point
each dashboard's webhook at `/api/paystack/webhook` or `/api/flutterwave/webhook`.
