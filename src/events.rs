//! Gateway-neutral events, dispatched from each gateway crate's verified webhook events.
//!
//! Each gateway crate checks its webhook's signature or hash, ignores replays and dispatches its
//! own events. [`PaymentsServiceProvider`](crate::PaymentsServiceProvider) listens to those and
//! dispatches these. If a listener of these events fails, the gateway's webhook route answers
//! `500` and forgets the event, so the gateway retries it.

use laravel::event::Event;
use laravel::queue::Queueable;
use serde::{Deserialize, Serialize};

use crate::{Gateway, Payment, Refund};

/// A payment succeeded.
///
/// It doesn't know what your order should cost, so a listener must still compare the amount with
/// the order's own price before fulfilling it, with [`Payment::ensure_paid`]:
///
/// ```ignore
/// async fn fulfil_order(event: Event<PaymentSucceeded>) -> laravel::Result<()> {
///     let order = Order::find_by_reference(&event.payment.reference).await?;
///     event.payment.ensure_paid(order.total())?;
///     order.mark_paid().await
/// }
/// ```
#[derive(Debug, Clone, Serialize, Deserialize, Event, Queueable)]
pub struct PaymentSucceeded {
    /// The gateway.
    pub gateway: Gateway,
    /// The payment.
    pub payment: Payment,
    /// Whether the payment was re-checked with the gateway's API. Flutterwave payments always
    /// are; Paystack's are unless `PAYSTACK_VERIFY_CHARGES` is off, in which case the signed
    /// webhook alone vouches for it.
    pub verified: bool,
}

/// A payment failed, as confirmed with the gateway's API. Only Flutterwave reports these.
#[derive(Debug, Clone, Serialize, Deserialize, Event, Queueable)]
pub struct PaymentFailed {
    /// The gateway.
    pub gateway: Gateway,
    /// The payment.
    pub payment: Payment,
}

/// A refund changed state. Only Paystack reports these.
#[derive(Debug, Clone, Serialize, Deserialize, Event, Queueable)]
pub struct RefundUpdated {
    /// The gateway.
    pub gateway: Gateway,
    /// The refund.
    pub refund: Refund,
}

#[cfg(feature = "paystack")]
pub(crate) async fn paystack_charge(event: Event<laravel_paystack::ChargeSucceeded>) -> laravel::Result<()> {
    PaymentSucceeded {
        gateway: Gateway::Paystack,
        payment: event.transaction.clone().into(),
        verified: event.verified,
    }
    .dispatch()
    .await
}

#[cfg(feature = "paystack")]
pub(crate) async fn paystack_refund(event: Event<laravel_paystack::RefundUpdated>) -> laravel::Result<()> {
    RefundUpdated {
        gateway: Gateway::Paystack,
        refund: event.refund.clone().into(),
    }
    .dispatch()
    .await
}

#[cfg(feature = "flutterwave")]
pub(crate) async fn flutterwave_charge(event: Event<laravel_flutterwave::ChargeSucceeded>) -> laravel::Result<()> {
    PaymentSucceeded {
        gateway: Gateway::Flutterwave,
        payment: event.transaction.clone().into(),
        verified: true,
    }
    .dispatch()
    .await
}

#[cfg(feature = "flutterwave")]
pub(crate) async fn flutterwave_failure(event: Event<laravel_flutterwave::ChargeFailed>) -> laravel::Result<()> {
    PaymentFailed {
        gateway: Gateway::Flutterwave,
        payment: event.transaction.clone().into(),
    }
    .dispatch()
    .await
}
