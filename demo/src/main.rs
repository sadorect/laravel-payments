//! A small Laravel Rust app for trying laravel-payments end to end on Paystack and Flutterwave.
//!
//! ```shell
//! cp .env.example .env && cargo run -- key:generate
//! cargo run -- migrate
//! cargo run            # http://localhost:8000
//! ```
//!
//! Expose it on a public https address (a tunnel), set `APP_URL` to it, and point both
//! dashboards' webhook URLs at `/api/paystack/webhook` and `/api/flutterwave/webhook`.

use std::process::ExitCode;

use laravel::Application;
use laravel::event::Event;
use laravel::model::{create, model, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::view::Html;
use laravel_payments::laravel_flutterwave::FlutterwaveServiceProvider;
use laravel_payments::laravel_paystack::PaystackServiceProvider;
use laravel_payments::{
    Checkout, Currency, Gateway, Money, PaymentFailed, PaymentSucceeded, Payments, PaymentsServiceProvider,
    RefundRequest, RefundUpdated,
};
use subtle::ConstantTimeEq;

laravel::db::migrations!(fn migrations = "database/migrations");

fn main() -> ExitCode {
    Application::configure()
        .with_migrations(migrations())
        .with_providers(|providers| {
            providers.add(PaystackServiceProvider);
            providers.add(FlutterwaveServiceProvider);
            providers.add(PaymentsServiceProvider);
        })
        .with_middleware(|middleware, _| {
            // A tunnel forwards from this machine, so trust it for the client's address and https.
            middleware.trust_proxies(["127.0.0.1", "::1"]);
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/", home);
                route.post("/pay", pay);
                route.get("/payments/callback", callback);
                route.post("/refund", refund);
            });
        })
        .with_events(|events, _| {
            events.listen(fulfil_order);
            events.listen(log_failure);
            events.listen(log_refund);
        })
        .run()
}

#[model]
pub struct Order {
    pub id: i64,
    pub reference: String,
    pub email: String,
    pub amount: i64,
    pub currency: String,
    pub gateway: String,
    pub status: String,
    pub payment_id: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Order {
    /// The price stored when the order was placed: what every payment is checked against.
    fn price(&self) -> laravel::Result<Money> {
        let currency = Currency::from_code(&self.currency).ok_or_else(|| laravel::abort(500))?;
        let subunits = u64::try_from(self.amount).map_err(|_| laravel::abort(500))?;
        Ok(Money::subunit(subunits, currency))
    }

    /// The gateway stored when the order was placed, never one from the request.
    fn stored_gateway(&self) -> laravel::Result<Gateway> {
        self.gateway.parse().map_err(|_| laravel::abort(500))
    }
}

#[model]
pub struct WebhookLog {
    pub id: i64,
    pub event: String,
    pub summary: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

// Pages

/// `GET /`: the forms, and what has happened so far.
pub async fn home(payments: Inject<Payments>) -> laravel::Result<Html> {
    let orders = Order::query().order_by(Order::id.desc()).limit(10).get().await?;
    let logs = WebhookLog::query()
        .order_by(WebhookLog::id.desc())
        .limit(20)
        .get()
        .await?;
    let csrf = laravel::session::csrf_field()?;
    let default = payments.default_gateway();
    let options: String = Gateway::ALL
        .into_iter()
        .filter(|gateway| payments.has(*gateway))
        .map(|gateway| {
            let selected = if gateway == default { " selected" } else { "" };
            format!("<option value=\"{gateway}\"{selected}>{gateway}</option>")
        })
        .collect();

    let order_rows: String = orders
        .iter()
        .map(|order| {
            let price = order.price().map(|price| price.to_string()).unwrap_or_default();
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape(&order.reference),
                escape(&order.gateway),
                escape(&order.email),
                escape(&price),
                escape(&order.status),
                escape(order.payment_id.as_deref().unwrap_or_default()),
            )
        })
        .collect();
    let log_rows: String = logs
        .iter()
        .map(|log| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape(&log.created_at.to_string()),
                escape(&log.event),
                escape(&log.summary)
            )
        })
        .collect();

    Ok(page(&format!(
        r#"<h1>laravel-payments demo</h1>
<p class="note">Test mode only. Paystack test card <code>4084 0840 8408 4081</code>, CVV <code>408</code>, any future expiry.
Flutterwave test card <code>5531 8866 5214 2950</code>, CVV <code>564</code>, expiry <code>09/32</code>, PIN <code>3310</code>, OTP <code>12345</code>.</p>

<section>
  <h2>1. Pay</h2>
  <form method="POST" action="/pay">{csrf}
    <label>Gateway <select name="gateway">{options}</select></label>
    <label>Email <input name="email" type="email" required value="ada@example.com"></label>
    <label>Amount (₦) <input name="amount" required value="100.50" inputmode="decimal"></label>
    <button>Pay</button>
  </form>
</section>

<section>
  <h2>2. Refund (admin)</h2>
  <p class="note">Needs your <code>DEMO_ADMIN_TOKEN</code>. Leave the amount empty for a full refund. The order's own gateway is used.</p>
  <form method="POST" action="/refund">{csrf}
    <label>Admin token <input name="token" type="password" required autocomplete="off"></label>
    <label>Order reference <input name="reference" required placeholder="demo-..."></label>
    <label>Amount (₦) <input name="amount" placeholder="full refund" inputmode="decimal"></label>
    <button>Refund</button>
  </form>
</section>

<section>
  <h2>Orders</h2>
  <table><tr><th>Reference</th><th>Gateway</th><th>Email</th><th>Amount</th><th>Status</th><th>Payment id</th></tr>{order_rows}</table>
</section>

<section>
  <h2>Events</h2>
  <p class="note">Refresh after paying. Webhook URLs: <code>{paystack}</code> and <code>{flutterwave}</code></p>
  <table><tr><th>When</th><th>Event</th><th>Summary</th></tr>{log_rows}</table>
</section>"#,
        paystack = escape(&format!("{}/api/paystack/webhook", env("APP_URL"))),
        flutterwave = escape(&format!("{}/api/flutterwave/webhook", env("APP_URL"))),
    )))
}

#[laravel::input]
pub struct PayForm {
    gateway: String,
    email: String,
    amount: String,
}

/// `POST /pay`: store an order with its price and gateway, then send the customer to checkout.
pub async fn pay(payments: Inject<Payments>, request: Request) -> laravel::Result<Redirect> {
    let form: PayForm = request.parse()?;
    let gateway: Gateway = form.gateway.parse().map_err(|_| laravel::abort(422))?;
    let price =
        Money::parse_major(&form.amount, Currency::Ngn).map_err(|error| laravel::abort_with(422, error.to_string()))?;
    let reference = format!("demo-{}", laravel::str::random(16).to_lowercase());

    create!(Order {
        reference: &reference,
        email: &form.email,
        amount: i64::try_from(price.subunits()).map_err(|_| laravel::abort(422))?,
        currency: price.currency().code(),
        gateway: gateway.name(),
        status: "pending",
        payment_id: None,
    })
    .await?;

    let session = payments
        .checkout(
            Checkout::new(&reference, &form.email, price)
                .via(gateway)
                .metadata(serde_json::json!({ "source": "laravel-payments demo" })),
        )
        .await?;

    Ok(Redirect::to(session.url))
}

#[laravel::query]
pub struct CallbackQuery {
    /// Paystack's name for the reference.
    reference: Option<String>,
    /// Flutterwave's.
    tx_ref: Option<String>,
    /// Flutterwave's claimed status: shown, never trusted.
    status: Option<String>,
}

/// `GET /payments/callback`: the customer is back from either gateway's checkout.
///
/// Everything in the URL comes from the browser. Only the reference is used, to find the order;
/// the gateway and price come from the order, and the payment from the gateway's API.
pub async fn callback(payments: Inject<Payments>, Query(query): Query<CallbackQuery>) -> laravel::Result<Html> {
    let Some(reference) = query.reference.or(query.tx_ref) else {
        return Ok(page("<h1>No reference</h1><p><a href=\"/\">Back</a></p>"));
    };
    let Some(order) = Order::first_where(Order::reference.eq(&reference)).await? else {
        return Ok(page("<h1>Unknown order</h1><p><a href=\"/\">Back</a></p>"));
    };
    let claimed = query.status.as_deref().unwrap_or("(none)");

    let message = match payments
        .verify_payment(order.stored_gateway()?, &order.reference, order.price()?)
        .await
    {
        Ok(payment) => {
            mark_paid(order, &payment.id).await?;
            format!(
                "<h1>Paid</h1><p>{} received for {} on {} (payment id {}).</p>",
                escape(&payment.amount.to_string()),
                escape(&reference),
                payment.gateway,
                escape(&payment.id),
            )
        }
        Err(error) => format!("<h1>Not paid</h1><p>{}</p>", escape(&error.to_string())),
    };

    Ok(page(&format!(
        "{message}<p class=\"note\">The redirect said <code>{}</code>; this page only trusts the gateway's API.</p><p><a href=\"/\">Back</a></p>",
        escape(claimed)
    )))
}

/// Mark an order paid. The callback and the webhook both call this, so it's idempotent.
async fn mark_paid(mut order: Order, payment_id: &str) -> laravel::Result<()> {
    if order.status != "paid" {
        update!(order {
            status: "paid",
            payment_id: Some(payment_id.to_owned()),
        })
        .await?;
    }
    Ok(())
}

#[laravel::input]
pub struct RefundForm {
    token: String,
    reference: String,
    amount: Option<String>,
}

/// `POST /refund`: refund an order on its own gateway. Admin only.
pub async fn refund(payments: Inject<Payments>, request: Request) -> laravel::Result<Html> {
    let form: RefundForm = request.parse()?;
    admin(&form.token)?;

    let Some(order) = Order::first_where(Order::reference.eq(&form.reference)).await? else {
        return Ok(page("<h1>Unknown order</h1><p><a href=\"/\">Back</a></p>"));
    };
    let request = match form
        .amount
        .as_deref()
        .map(str::trim)
        .filter(|amount| !amount.is_empty())
    {
        Some(amount) => Money::parse_major(amount, order.price()?.currency())
            .map(|amount| RefundRequest::partial(&order.reference, amount))
            .map_err(|error| laravel::abort_with(422, error.to_string()))?,
        None => RefundRequest::full(&order.reference),
    };

    let body = match payments
        .refund(order.stored_gateway()?, request.reason("laravel-payments demo"))
        .await
    {
        Ok(refund) => {
            log(
                "Refund",
                format!(
                    "{} {} on {}: {:?}",
                    order.reference, refund.amount, refund.gateway, refund.status
                ),
            )
            .await?;
            format!(
                "<h1>Refund started</h1><p>{} for {}: {}.</p>",
                escape(&refund.amount.to_string()),
                escape(&order.reference),
                escape(&format!("{:?}", refund.status)),
            )
        }
        Err(error) => format!("<h1>Refund refused</h1><p>{}</p>", escape(&error.to_string())),
    };

    Ok(page(&format!("{body}<p><a href=\"/\">Back</a></p>")))
}

fn admin(token: &str) -> laravel::Result<()> {
    let expected = env("DEMO_ADMIN_TOKEN");
    if expected.len() < 24 || !bool::from(expected.as_bytes().ct_eq(token.as_bytes())) {
        tracing::warn!("Rejected a demo admin action with a wrong token");
        return Err(laravel::abort(403));
    }
    Ok(())
}

// Listeners

async fn log(event: &str, summary: String) -> laravel::Result<()> {
    create!(WebhookLog { event, summary }).await?;
    Ok(())
}

/// A payment confirmed by a webhook: mark the order paid if the amount matches its own price.
async fn fulfil_order(event: Event<PaymentSucceeded>) -> laravel::Result<()> {
    let payment = &event.payment;
    let Some(order) = Order::first_where(Order::reference.eq(&payment.reference)).await? else {
        return log("PaymentSucceeded", format!("{} for an unknown order", payment.amount)).await;
    };
    if order.stored_gateway()? != event.gateway {
        return log(
            "PaymentSucceeded",
            format!("refused: {} was placed on {}", order.reference, order.gateway),
        )
        .await;
    }
    match payment.ensure_paid(order.price()?) {
        Ok(()) => {
            let reference = order.reference.clone();
            mark_paid(order, &payment.id).await?;
            log(
                "PaymentSucceeded",
                format!(
                    "{reference} paid {} on {} (verified: {})",
                    payment.amount, event.gateway, event.verified
                ),
            )
            .await
        }
        Err(error) => log("PaymentSucceeded", format!("refused: {error}")).await,
    }
}

async fn log_failure(event: Event<PaymentFailed>) -> laravel::Result<()> {
    log(
        "PaymentFailed",
        format!(
            "{} on {}: {:?}",
            event.payment.reference, event.gateway, event.payment.status
        ),
    )
    .await
}

async fn log_refund(event: Event<RefundUpdated>) -> laravel::Result<()> {
    log(
        "RefundUpdated",
        format!("{} {:?} on {}", event.refund.amount, event.refund.status, event.gateway),
    )
    .await
}

// Helpers

fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_default().trim_end_matches('/').to_owned()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn page(body: &str) -> Html {
    Html::raw(format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>laravel-payments demo</title>
<style>
  body {{ font-family: system-ui, sans-serif; max-width: 52rem; margin: 2rem auto; padding: 0 1rem; color: #1b1b1b; line-height: 1.5; }}
  section {{ border: 1px solid #e3e3e3; border-radius: 10px; padding: 1rem 1.25rem; margin: 1rem 0; }}
  form {{ display: flex; flex-wrap: wrap; gap: .75rem; align-items: end; }}
  label {{ display: flex; flex-direction: column; font-size: .85rem; flex: 1 1 12rem; }}
  input, select {{ padding: .5rem; border: 1px solid #ccc; border-radius: 6px; font-size: 1rem; }}
  button {{ padding: .6rem 1rem; border: 0; border-radius: 6px; background: #2b6cb0; color: #fff; font-size: 1rem; cursor: pointer; }}
  table {{ width: 100%; border-collapse: collapse; font-size: .9rem; display: block; overflow-x: auto; }}
  th, td {{ text-align: left; padding: .4rem; border-bottom: 1px solid #eee; white-space: nowrap; }}
  .note {{ color: #555; font-size: .9rem; }}
  code {{ background: #f4f4f4; padding: 0 .25rem; border-radius: 4px; }}
</style>
</head>
<body>
{body}
</body>
</html>"#
    ))
}
