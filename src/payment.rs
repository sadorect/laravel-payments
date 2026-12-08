//! Gateway-neutral checkout, payment and refund types.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Gateway, Money, PaymentStatus, PaymentsError, RefundStatus};

/// The longest reference either gateway accepts.
pub(crate) const MAX_REFERENCE_LEN: usize = 100;

/// Check a reference against the rules both gateways share: 1 to 100 characters of ASCII letters,
/// digits, `-`, `.`, `=` and `_`. Anything else could be rejected by one gateway and not the
/// other, or end up in a URL path.
pub(crate) fn validate_reference(reference: &str) -> Result<(), PaymentsError> {
    let valid = !reference.is_empty()
        && reference.len() <= MAX_REFERENCE_LEN
        && reference
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'=' | b'_'));
    if valid {
        Ok(())
    } else {
        Err(PaymentsError::Invalid(
            "the reference must be 1 to 100 letters, digits, `-`, `.`, `=` or `_`".into(),
        ))
    }
}

/// Check that a URL is absolute http or https, with a host.
pub(crate) fn validate_url(url: &str) -> Result<(), PaymentsError> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    let host = rest.map(|rest| rest.split(['/', '?', '#']).next().unwrap_or_default());
    match host {
        Some(host) if !host.is_empty() && !url.chars().any(char::is_whitespace) => Ok(()),
        _ => Err(PaymentsError::Invalid(
            "the callback URL must be an absolute http or https URL".into(),
        )),
    }
}

/// A payment to start on a gateway's hosted checkout.
///
/// The reference is yours, unique for every payment, and should identify the order in your
/// database: you need it, the gateway and the expected amount to verify the payment later.
#[derive(Debug, Clone)]
pub struct Checkout {
    pub(crate) gateway: Option<Gateway>,
    pub(crate) reference: String,
    pub(crate) email: String,
    pub(crate) amount: Money,
    pub(crate) callback_url: Option<String>,
    pub(crate) customer_name: Option<String>,
    pub(crate) metadata: Option<Value>,
}

impl Checkout {
    /// Charge `amount` to the customer with this email address, under your `reference`.
    #[must_use]
    pub fn new(reference: impl Into<String>, email: impl Into<String>, amount: Money) -> Self {
        Self {
            gateway: None,
            reference: reference.into(),
            email: email.into(),
            amount,
            callback_url: None,
            customer_name: None,
            metadata: None,
        }
    }

    /// Use this gateway instead of the default one (`PAYMENTS_GATEWAY`).
    #[must_use]
    pub fn via(mut self, gateway: Gateway) -> Self {
        self.gateway = Some(gateway);
        self
    }

    /// Where to send the customer after checkout, instead of `PAYMENTS_CALLBACK_URL`.
    ///
    /// The gateway adds its own query parameters to it. They can be forged, so the callback must
    /// still verify the payment on the server.
    #[must_use]
    pub fn callback_url(mut self, url: impl Into<String>) -> Self {
        self.callback_url = Some(url.into());
        self
    }

    /// The customer's name, where the gateway shows it.
    #[must_use]
    pub fn customer_name(mut self, name: impl Into<String>) -> Self {
        self.customer_name = Some(name.into());
        self
    }

    /// A JSON object stored with the payment and returned when it's verified.
    ///
    /// Don't put secrets or card data in it: the gateway shows it in its dashboard.
    #[must_use]
    pub fn metadata(mut self, metadata: Value) -> Self {
        self.metadata = Some(metadata);
        self
    }

    /// Your reference.
    #[must_use]
    pub fn reference(&self) -> &str {
        &self.reference
    }

    /// The amount to charge.
    #[must_use]
    pub const fn amount(&self) -> Money {
        self.amount
    }

    pub(crate) fn validate(&self) -> Result<(), PaymentsError> {
        validate_reference(&self.reference)?;
        if self.amount.is_zero() {
            return Err(PaymentsError::Invalid("the amount must be more than zero".into()));
        }
        if let Some(metadata) = &self.metadata
            && !metadata.is_object()
        {
            return Err(PaymentsError::Invalid("the metadata must be a JSON object".into()));
        }
        Ok(())
    }
}

/// A started checkout: send the customer to `url`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckoutSession {
    /// The gateway the payment was started on. Store it with the order: verifying and refunding
    /// need it.
    pub gateway: Gateway,
    /// The gateway's hosted checkout page.
    pub url: String,
    /// Your reference.
    pub reference: String,
}

/// A payment as the gateway's API reports it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Payment {
    /// The gateway.
    pub gateway: Gateway,
    /// The gateway's own id for the payment.
    pub id: String,
    /// Your reference.
    pub reference: String,
    /// Its state.
    pub status: PaymentStatus,
    /// The amount, in the currency charged.
    pub amount: Money,
    /// The customer's email address, when the gateway reports it.
    pub customer_email: Option<String>,
    /// How the customer paid, such as `card` or `bank_transfer`, as the gateway names it.
    pub channel: Option<String>,
    /// When it was paid (Paystack) or created (Flutterwave), as the gateway writes it.
    pub paid_at: Option<String>,
    /// The metadata given at checkout, or `null`.
    pub metadata: Value,
}

impl Payment {
    /// Whether the gateway reports the payment as paid.
    #[must_use]
    pub fn is_paid(&self) -> bool {
        self.status.is_paid()
    }

    /// Succeed only if the payment was paid, in full, in the expected currency.
    ///
    /// Take `expected` from your own database, never from the request.
    pub fn ensure_paid(&self, expected: Money) -> Result<(), PaymentsError> {
        if !self.is_paid() {
            return Err(PaymentsError::NotPaid {
                reference: self.reference.clone(),
                status: self.status.clone(),
            });
        }
        if self.amount != expected {
            return Err(PaymentsError::AmountMismatch {
                reference: self.reference.clone(),
                expected,
                paid: self.amount,
            });
        }
        Ok(())
    }
}

/// A refund to request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefundRequest {
    pub(crate) reference: String,
    pub(crate) amount: Option<Money>,
    pub(crate) reason: Option<String>,
}

impl RefundRequest {
    /// Refund the whole payment with your reference.
    #[must_use]
    pub fn full(reference: impl Into<String>) -> Self {
        Self {
            reference: reference.into(),
            amount: None,
            reason: None,
        }
    }

    /// Refund part of the payment with your reference.
    #[must_use]
    pub fn partial(reference: impl Into<String>, amount: Money) -> Self {
        Self {
            reference: reference.into(),
            amount: Some(amount),
            reason: None,
        }
    }

    /// Why, for your records at the gateway.
    #[must_use]
    pub fn reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }

    pub(crate) fn validate(&self) -> Result<(), PaymentsError> {
        validate_reference(&self.reference)?;
        if self.amount.is_some_and(Money::is_zero) {
            return Err(PaymentsError::Invalid(
                "the refund amount must be more than zero".into(),
            ));
        }
        Ok(())
    }
}

/// A refund as the gateway reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refund {
    /// The gateway.
    pub gateway: Gateway,
    /// The gateway's own id for the refund.
    pub id: String,
    /// The amount refunded.
    pub amount: Money,
    /// Its state.
    pub status: RefundStatus,
    /// The reference of the refunded payment, when the gateway includes it.
    pub reference: Option<String>,
}

#[cfg(feature = "paystack")]
impl From<laravel_paystack::Transaction> for Payment {
    fn from(transaction: laravel_paystack::Transaction) -> Self {
        Self {
            gateway: Gateway::Paystack,
            id: transaction.id.to_string(),
            reference: transaction.reference,
            status: transaction.status.into(),
            amount: transaction.amount.into(),
            customer_email: transaction.customer_email,
            channel: transaction.channel,
            paid_at: transaction.paid_at,
            metadata: transaction.metadata,
        }
    }
}

#[cfg(feature = "flutterwave")]
impl From<laravel_flutterwave::Transaction> for Payment {
    fn from(transaction: laravel_flutterwave::Transaction) -> Self {
        Self {
            gateway: Gateway::Flutterwave,
            id: transaction.id.to_string(),
            reference: transaction.reference,
            status: transaction.status.into(),
            amount: transaction.amount.into(),
            customer_email: transaction.customer_email,
            channel: transaction.payment_type,
            paid_at: transaction.created_at,
            metadata: transaction.meta,
        }
    }
}

#[cfg(feature = "paystack")]
impl From<laravel_paystack::Refund> for Refund {
    fn from(refund: laravel_paystack::Refund) -> Self {
        Self {
            gateway: Gateway::Paystack,
            id: refund.id.to_string(),
            amount: refund.amount.into(),
            status: refund.status.into(),
            reference: refund.transaction_reference,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Currency;

    #[test]
    fn references_follow_both_gateways_rules() {
        assert!(validate_reference("order-1042_a.b=c").is_ok());
        assert!(validate_reference("").is_err());
        assert!(validate_reference("order/1042").is_err());
        assert!(validate_reference("order 1042").is_err());
        assert!(validate_reference(&"a".repeat(MAX_REFERENCE_LEN)).is_ok());
        assert!(validate_reference(&"a".repeat(MAX_REFERENCE_LEN + 1)).is_err());
    }

    #[test]
    fn callback_urls_must_be_absolute() {
        assert!(validate_url("https://shop.example.com/callback").is_ok());
        assert!(validate_url("http://localhost:8000/callback").is_ok());
        assert!(validate_url("/callback").is_err());
        assert!(validate_url("javascript:alert(1)").is_err());
        assert!(validate_url("https:///callback").is_err());
        assert!(validate_url("https://shop.example.com/a b").is_err());
    }

    #[test]
    fn checkout_metadata_must_be_an_object() {
        let naira = Money::subunit(100, Currency::Ngn);
        assert!(
            Checkout::new("r1", "a@b.co", naira)
                .metadata(serde_json::json!([1]))
                .validate()
                .is_err()
        );
        assert!(
            Checkout::new("r1", "a@b.co", naira)
                .metadata(serde_json::json!({"a": 1}))
                .validate()
                .is_ok()
        );
        assert!(
            Checkout::new("r1", "a@b.co", Money::subunit(0, Currency::Ngn))
                .validate()
                .is_err()
        );
    }

    fn payment(status: PaymentStatus, amount: Money) -> Payment {
        Payment {
            gateway: Gateway::Paystack,
            id: "1".into(),
            reference: "r1".into(),
            status,
            amount,
            customer_email: None,
            channel: None,
            paid_at: None,
            metadata: Value::Null,
        }
    }

    #[test]
    fn ensure_paid_checks_status_amount_and_currency() {
        let naira = Money::subunit(500_000, Currency::Ngn);
        assert!(payment(PaymentStatus::Paid, naira).ensure_paid(naira).is_ok());
        assert!(matches!(
            payment(PaymentStatus::Pending, naira).ensure_paid(naira),
            Err(PaymentsError::NotPaid { .. })
        ));
        assert!(matches!(
            payment(PaymentStatus::Paid, Money::subunit(100, Currency::Ngn)).ensure_paid(naira),
            Err(PaymentsError::AmountMismatch { .. })
        ));
        assert!(matches!(
            payment(PaymentStatus::Paid, Money::subunit(500_000, Currency::Ghs)).ensure_paid(naira),
            Err(PaymentsError::AmountMismatch { .. })
        ));
    }
}
