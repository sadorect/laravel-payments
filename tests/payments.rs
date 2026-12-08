//! Tests for checkout, verification, refunds and events across both gateways.

#![cfg(all(feature = "paystack", feature = "flutterwave"))]
#![allow(clippy::needless_pass_by_value)]

use laravel::event;
use laravel::foundation::ApplicationBuilder;
use laravel::http::Method;
use laravel::http::client;
use laravel::testing::prelude::*;
use laravel_payments::laravel_flutterwave::FlutterwaveServiceProvider;
use laravel_payments::laravel_paystack::{PaystackServiceProvider, Secret, signature};
use laravel_payments::{
    Checkout, Currency, Gateway, Money, PaymentFailed, PaymentStatus, PaymentSucceeded, Payments, PaymentsError,
    PaymentsServiceProvider, RefundRequest, RefundStatus, RefundUpdated,
};
use serde_json::{Value, json};

const PAYSTACK_KEY: &str = "sk_test_0123456789abcdef";
const PAYSTACK_WEBHOOK_SECRET: &str = "whsec_test_signing_secret";
const FLUTTERWAVE_KEY: &str = "FLWSECK_TEST-0123456789abcdef-X";
const FLUTTERWAVE_HASH: &str = "a-long-random-webhook-hash-for-tests";
const CALLBACK: &str = "https://shop.example.com/payments/callback";

fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        // Every setting is pinned, so a developer's own `.env` can't change the tests.
        .with_envs([
            ("PAYSTACK_SECRET_KEY", PAYSTACK_KEY),
            ("PAYSTACK_WEBHOOK_SECRET", PAYSTACK_WEBHOOK_SECRET),
            ("FLUTTERWAVE_SECRET_KEY", FLUTTERWAVE_KEY),
            ("FLUTTERWAVE_PUBLIC_KEY", ""),
            ("FLUTTERWAVE_WEBHOOK_HASH", FLUTTERWAVE_HASH),
            ("FLUTTERWAVE_WEBHOOK_ALLOWED_IPS", ""),
            ("PAYMENTS_GATEWAY", "paystack"),
            ("PAYMENTS_CALLBACK_URL", CALLBACK),
        ])
        .with_providers(|providers| {
            providers.add(PaystackServiceProvider);
            providers.add(FlutterwaveServiceProvider);
            providers.add(PaymentsServiceProvider);
        })
}

fn create() -> Application {
    configure().create()
}

/// A route that fulfils an order worth NGN 5,000, as an application's callback would.
async fn fulfil(payments: laravel::container::Inject<Payments>) -> laravel::Result<&'static str> {
    payments
        .verify_payment(Gateway::Paystack, "order-1", naira(5_000))
        .await?;
    Ok("fulfilled")
}

fn create_with_route() -> Application {
    configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/fulfil", fulfil);
            });
        })
        .create()
}

fn naira(amount: u64) -> Money {
    Money::major(amount, Currency::Ngn).unwrap()
}

fn paystack_transaction(id: u64, reference: &str, status: &str, amount: u64) -> Value {
    json!({
        "id": id,
        "domain": "test",
        "status": status,
        "reference": reference,
        "amount": amount,
        "currency": "NGN",
        "channel": "card",
        "paid_at": "2026-12-08T10:00:00.000Z",
        "metadata": { "order_id": 1042 },
        "customer": { "email": "ada@example.com" },
    })
}

fn paystack_ok(data: Value) -> Value {
    json!({ "status": true, "message": "ok", "data": data })
}

fn flutterwave_transaction(id: u64, reference: &str, status: &str, amount: Value) -> Value {
    json!({
        "id": id,
        "tx_ref": reference,
        "flw_ref": "FLW-MOCK-123",
        "amount": amount,
        "currency": "NGN",
        "charged_amount": amount,
        "status": status,
        "payment_type": "card",
        "created_at": "2026-12-08T10:00:00.000Z",
        "customer": { "email": "ada@example.com" },
        "meta": null,
    })
}

fn flutterwave_ok(data: Value) -> Value {
    json!({ "status": "success", "message": "ok", "data": data })
}

#[laravel::test(app = create)]
async fn checkout_uses_the_default_gateway_and_callback(app: Application) {
    let http = client::fake()
        .with(
            "api.paystack.co/transaction/initialize",
            paystack_ok(json!({
                "authorization_url": "https://checkout.paystack.com/abc",
                "access_code": "abc",
                "reference": "order-1042",
            })),
        )
        .prevent_stray_requests();
    let payments = app.resolve::<Payments>().await;

    let session = payments
        .checkout(Checkout::new("order-1042", "ada@example.com", naira(5_000)).metadata(json!({ "order_id": 1042 })))
        .await
        .unwrap();

    assert_eq!(session.gateway, Gateway::Paystack);
    assert_eq!(session.url, "https://checkout.paystack.com/abc");
    assert_eq!(session.reference, "order-1042");
    http.assert_sent(|request| {
        request.method() == Method::POST
            && request.data()["reference"] == "order-1042"
            && request.data()["amount"] == "500000"
            && request.data()["callback_url"] == CALLBACK
            && request.data()["metadata"]["order_id"] == 1042
    });
}

#[laravel::test(app = create)]
async fn checkout_can_pick_flutterwave(app: Application) {
    let http = client::fake()
        .with(
            "api.flutterwave.com/v3/payments",
            json!({
                "status": "success",
                "message": "Hosted Link",
                "data": { "link": "https://checkout.flutterwave.com/v3/hosted/pay/flwlnk-abc" },
            }),
        )
        .prevent_stray_requests();
    let payments = app.resolve::<Payments>().await;

    let session = payments
        .checkout(
            Checkout::new(
                "order-7",
                "ada@example.com",
                Money::parse_major("100.50", Currency::Ngn).unwrap(),
            )
            .via(Gateway::Flutterwave)
            .customer_name("Ada Lovelace"),
        )
        .await
        .unwrap();

    assert_eq!(session.gateway, Gateway::Flutterwave);
    assert_eq!(session.url, "https://checkout.flutterwave.com/v3/hosted/pay/flwlnk-abc");
    http.assert_sent(|request| {
        request.data()["tx_ref"] == "order-7"
            && request.data()["amount"] == json!(100.5)
            && request.data()["redirect_url"] == CALLBACK
            && request.data()["customer"]["name"] == "Ada Lovelace"
    });
}

#[laravel::test(app = create)]
async fn invalid_checkouts_never_reach_a_gateway(app: Application) {
    let http = client::fake();
    let payments = app.resolve::<Payments>().await;
    let euros = Money::major(10, Currency::Eur).unwrap();

    let cases = [
        (Checkout::new("../../admin", "ada@example.com", naira(5)), "reference"),
        (
            Checkout::new("order-1", "ada@example.com", Money::subunit(0, Currency::Ngn)),
            "zero",
        ),
        (Checkout::new("order-1", "ada@example.com", euros), "currency"),
        (
            Checkout::new("order-1", "ada@example.com", naira(5)).callback_url("javascript:alert(1)"),
            "callback",
        ),
        (
            Checkout::new("order-1", "ada@example.com", naira(5)).metadata(json!("text")),
            "metadata",
        ),
    ];
    for (checkout, case) in cases {
        let result = payments.checkout(checkout).await;
        assert!(
            matches!(
                result,
                Err(PaymentsError::Invalid(_) | PaymentsError::UnsupportedCurrency { .. })
            ),
            "{case}: {result:?}"
        );
    }
    http.assert_nothing_sent();
}

#[laravel::test(app = create)]
async fn verify_payment_checks_status_and_amount(app: Application) {
    let _http = client::fake()
        .with(
            "api.paystack.co/transaction/verify/paid",
            paystack_ok(paystack_transaction(1, "paid", "success", 500_000)),
        )
        .with(
            "api.paystack.co/transaction/verify/abandoned",
            paystack_ok(paystack_transaction(2, "abandoned", "abandoned", 500_000)),
        )
        .with(
            "api.paystack.co/transaction/verify/short",
            paystack_ok(paystack_transaction(3, "short", "success", 100)),
        )
        .prevent_stray_requests();
    let payments = app.resolve::<Payments>().await;

    let payment = payments
        .verify_payment(Gateway::Paystack, "paid", naira(5_000))
        .await
        .unwrap();
    assert_eq!(payment.id, "1");
    assert_eq!(payment.status, PaymentStatus::Paid);
    assert_eq!(payment.channel.as_deref(), Some("card"));
    assert_eq!(payment.metadata["order_id"], 1042);

    assert!(matches!(
        payments
            .verify_payment(Gateway::Paystack, "abandoned", naira(5_000))
            .await,
        Err(PaymentsError::NotPaid {
            status: PaymentStatus::Abandoned,
            ..
        })
    ));
    assert!(matches!(
        payments.verify_payment(Gateway::Paystack, "short", naira(5_000)).await,
        Err(PaymentsError::AmountMismatch { .. })
    ));
}

#[laravel::test(app = create)]
async fn a_payment_for_another_reference_is_refused(app: Application) {
    let _http = client::fake()
        .with(
            "api.flutterwave.com/v3/transactions/verify_by_reference*",
            flutterwave_ok(flutterwave_transaction(
                9,
                "someone-elses-order",
                "successful",
                json!(5000),
            )),
        )
        .prevent_stray_requests();
    let payments = app.resolve::<Payments>().await;

    let result = payments
        .verify_payment(Gateway::Flutterwave, "order-1", naira(5_000))
        .await;

    assert!(matches!(result, Err(PaymentsError::Rejected { .. })), "{result:?}");
}

#[laravel::test(app = create)]
async fn a_gateway_outage_is_reported_as_unavailable(app: Application) {
    let _http = client::fake()
        .with("api.paystack.co/*", client::response().status(503))
        .prevent_stray_requests();
    let payments = app.resolve::<Payments>().await;

    let result = payments.verify(Gateway::Paystack, "order-1").await;

    assert!(
        matches!(
            result,
            Err(PaymentsError::Unavailable(Gateway::Paystack) | PaymentsError::Rejected { .. })
        ),
        "{result:?}"
    );
}

#[laravel::test(app = create)]
async fn flutterwave_refunds_find_the_transaction_by_reference(app: Application) {
    let http = client::fake()
        .with(
            "api.flutterwave.com/v3/transactions/verify_by_reference*",
            flutterwave_ok(flutterwave_transaction(75923, "order-1", "successful", json!(10000))),
        )
        .with(
            "api.flutterwave.com/v3/transactions/75923/verify",
            flutterwave_ok(flutterwave_transaction(75923, "order-1", "successful", json!(10000))),
        )
        .with(
            "api.flutterwave.com/v3/transactions/75923/refund",
            flutterwave_ok(json!({
                "id": 8612,
                "tx_id": 4_075_923,
                "amount_refunded": 6900,
                "status": "completed",
                "destination": "payment_source",
                "created_at": "2026-12-08T09:18:37.366Z",
            })),
        )
        .prevent_stray_requests();
    let payments = app.resolve::<Payments>().await;

    let refund = payments
        .refund(
            Gateway::Flutterwave,
            RefundRequest::partial("order-1", naira(6_900)).reason("Out of stock"),
        )
        .await
        .unwrap();

    assert_eq!(refund.id, "8612");
    assert_eq!(refund.amount, naira(6_900));
    assert_eq!(refund.status, RefundStatus::Completed);
    assert_eq!(refund.reference.as_deref(), Some("order-1"));
    http.assert_sent(|request| {
        request.url() == "https://api.flutterwave.com/v3/transactions/75923/refund"
            && request.data()["amount"] == json!(6900)
            && request.data()["comments"] == "Out of stock"
    });
}

#[laravel::test(app = create)]
async fn paystack_refunds_go_by_reference(app: Application) {
    let http = client::fake()
        .with(
            "api.paystack.co/transaction/verify/order-1",
            paystack_ok(paystack_transaction(1, "order-1", "success", 500_000)),
        )
        .with(
            "api.paystack.co/refund",
            paystack_ok(json!({
                "id": 77,
                "amount": 500_000,
                "currency": "NGN",
                "status": "pending",
                "transaction": { "reference": "order-1" },
            })),
        )
        .prevent_stray_requests();
    let payments = app.resolve::<Payments>().await;

    let refund = payments
        .refund(Gateway::Paystack, RefundRequest::full("order-1"))
        .await
        .unwrap();

    assert_eq!(refund.id, "77");
    assert_eq!(refund.amount, naira(5_000));
    assert_eq!(refund.status, RefundStatus::Pending);
    http.assert_sent(|request| request.url() == "https://api.paystack.co/refund");
}

#[laravel::test(app = create)]
async fn a_verified_paystack_webhook_dispatches_payment_succeeded(app: Application) {
    let events = event::fake().only::<PaymentSucceeded>();
    let _http = client::fake()
        .with(
            "api.paystack.co/transaction/verify/order-1042",
            paystack_ok(paystack_transaction(9001, "order-1042", "success", 500_000)),
        )
        .prevent_stray_requests();
    let body = json!({
        "event": "charge.success",
        "data": paystack_transaction(9001, "order-1042", "success", 500_000),
    })
    .to_string();
    let signed = signature::sign(
        body.as_bytes(),
        &Secret::new(PAYSTACK_WEBHOOK_SECRET),
        "whk_test",
        laravel::now().timestamp().as_second(),
    );

    app.post("/api/paystack/webhook")
        .header("paystack-signature", signed)
        .body(body)
        .await
        .assert_ok();

    events.assert_dispatched_where::<PaymentSucceeded>(|event| {
        event.gateway == Gateway::Paystack
            && event.verified
            && event.payment.reference == "order-1042"
            && event.payment.ensure_paid(naira(5_000)).is_ok()
    });
}

#[laravel::test(app = create)]
async fn an_unsigned_paystack_webhook_dispatches_nothing(app: Application) {
    let events = event::fake();
    let http = client::fake();
    let body = json!({
        "event": "charge.success",
        "data": paystack_transaction(9001, "order-1042", "success", 500_000),
    })
    .to_string();

    app.post("/api/paystack/webhook").body(body).await.assert_unauthorized();

    events.assert_nothing_dispatched();
    http.assert_nothing_sent();
}

#[laravel::test(app = create)]
async fn flutterwave_webhooks_dispatch_success_and_failure(app: Application) {
    let events = event::fake().only::<PaymentSucceeded>().only::<PaymentFailed>();
    let _http = client::fake()
        .with(
            "api.flutterwave.com/v3/transactions/501/verify",
            flutterwave_ok(flutterwave_transaction(501, "order-paid", "successful", json!(5000))),
        )
        .with(
            "api.flutterwave.com/v3/transactions/502/verify",
            flutterwave_ok(flutterwave_transaction(502, "order-failed", "failed", json!(5000))),
        )
        .prevent_stray_requests();

    for (id, reference, status) in [(501, "order-paid", "successful"), (502, "order-failed", "failed")] {
        let body = json!({
            "event": "charge.completed",
            "data": flutterwave_transaction(id, reference, status, json!(5000)),
        })
        .to_string();
        app.post("/api/flutterwave/webhook")
            .header("verif-hash", FLUTTERWAVE_HASH)
            .body(body)
            .await
            .assert_ok();
    }

    events.assert_dispatched_where::<PaymentSucceeded>(|event| {
        event.gateway == Gateway::Flutterwave && event.verified && event.payment.reference == "order-paid"
    });
    events.assert_dispatched_where::<PaymentFailed>(|event| {
        event.payment.reference == "order-failed" && event.payment.status == PaymentStatus::Failed
    });
    events.assert_not_dispatched::<RefundUpdated>();
}

#[laravel::test(app = create)]
async fn the_client_hides_its_gateways_secrets(app: Application) {
    let payments = app.resolve::<Payments>().await;

    let debug = format!("{payments:?}");

    assert!(
        !debug.contains(PAYSTACK_KEY) && !debug.contains(FLUTTERWAVE_KEY),
        "{debug}"
    );
    assert!(payments.has(Gateway::Paystack) && payments.has(Gateway::Flutterwave));
}

#[laravel::test(app = create_with_route)]
async fn an_underpaid_order_renders_as_payment_required(app: Application) {
    let _http = client::fake()
        .with(
            "api.paystack.co/transaction/verify/order-1",
            paystack_ok(paystack_transaction(1, "order-1", "success", 100)),
        )
        .prevent_stray_requests();

    app.get("/fulfil")
        .header("accept", "application/json")
        .await
        .assert_status(402);
}
