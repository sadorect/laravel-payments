# Security

## Reporting a vulnerability

Please don't open a public issue. Report it privately through GitHub's **Report a vulnerability** button on the repository's Security tab. You'll get a reply within 7 days.

## Where the checks live

This crate adds no webhook routes and holds no keys of its own. Signature and hash checks, replay protection, body limits, IP allow-lists, checkout URL checks and refund guards are done by `laravel-paystack` and `laravel-flutterwave`; see their `SECURITY.md`. This crate only dispatches its events from theirs, so a webhook that fails their checks never reaches a `PaymentSucceeded` listener.

## What this crate adds

| Threat | Defence |
| --- | --- |
| Spoofed "payment succeeded" redirects | `verify_payment` looks the payment up with the gateway's API by your reference and checks status, amount and currency against the price you pass in. |
| A gateway answering for another payment | `verify` and Flutterwave refunds refuse a payment whose reference differs from the one asked for. |
| Paying in the wrong currency | `Money` carries its currency, amounts in different currencies never compare equal, and a currency the gateway doesn't charge in is refused before any request. |
| Injection in references | References follow the stricter rules both gateways share (1–100 of `A–Z a–z 0–9 - . = _`) and are checked before any request. |
| Open redirects through callback URLs | Callback URLs must be absolute `http`/`https` URLs with a host; `PAYMENTS_CALLBACK_URL` is checked at startup. |
| Leaked keys | `Payments`' `Debug` output names the enabled gateways only. Startup errors name variables, never values. |
| Errors rendered with the wrong status | Gateway errors are mapped, not wrapped, so the framework renders `402`, `422`, `502` or `503` rather than a generic `500` that might be retried or logged with details. |

## What it can't do for you

- **Check your prices.** `PaymentSucceeded` proves the gateway took the money. Call `payment.ensure_paid(order.total())` with the amount from your own database.
- **Remember the gateway.** Store `CheckoutSession::gateway` with the order and pass it back when verifying or refunding; never take it from the request.
- **Make listeners idempotent.** A payment can be confirmed by both the callback and the webhook, and a queued listener can be retried.
- **Check `verified`.** With `PAYSTACK_VERIFY_CHARGES=false`, Paystack payments are vouched for by the signed webhook alone; `PaymentSucceeded::verified` is then `false`.
