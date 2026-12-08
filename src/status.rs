//! Gateway-neutral payment and refund states.

use serde::{Deserialize, Serialize};

/// A payment's state, grouped from each gateway's own statuses.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum PaymentStatus {
    /// Paid. Still check the amount and currency before giving value.
    Paid,
    /// Waiting on the customer, the bank or the gateway.
    Pending,
    /// The charge failed.
    Failed,
    /// The customer left or cancelled checkout.
    Abandoned,
    /// The payment was reversed after it succeeded.
    Reversed,
    /// A status not grouped yet, as the gateway wrote it.
    Other(String),
}

impl PaymentStatus {
    /// Whether the payment succeeded.
    #[must_use]
    pub fn is_paid(&self) -> bool {
        *self == Self::Paid
    }

    /// Whether the payment can't change any more without a new charge.
    #[must_use]
    pub fn is_final(&self) -> bool {
        matches!(self, Self::Paid | Self::Failed | Self::Abandoned | Self::Reversed)
    }
}

/// A refund's state, grouped from each gateway's own statuses.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RefundStatus {
    /// Waiting or being processed.
    Pending,
    /// Sent back to the customer.
    Completed,
    /// Failed.
    Failed,
    /// A status not grouped yet, as the gateway wrote it.
    Other(String),
}

#[cfg(feature = "paystack")]
impl From<laravel_paystack::TransactionStatus> for PaymentStatus {
    fn from(status: laravel_paystack::TransactionStatus) -> Self {
        use laravel_paystack::TransactionStatus as S;
        match status {
            S::Success => Self::Paid,
            S::Ongoing | S::Pending | S::Processing | S::Queued => Self::Pending,
            S::Failed => Self::Failed,
            S::Abandoned => Self::Abandoned,
            S::Reversed => Self::Reversed,
            S::Other(other) => Self::Other(other),
        }
    }
}

#[cfg(feature = "flutterwave")]
impl From<laravel_flutterwave::TransactionStatus> for PaymentStatus {
    fn from(status: laravel_flutterwave::TransactionStatus) -> Self {
        use laravel_flutterwave::TransactionStatus as S;
        match status {
            S::Successful => Self::Paid,
            S::Pending => Self::Pending,
            S::Failed => Self::Failed,
            S::Cancelled => Self::Abandoned,
            S::Other(other) => Self::Other(other),
        }
    }
}

#[cfg(feature = "paystack")]
impl From<laravel_paystack::RefundStatus> for RefundStatus {
    fn from(status: laravel_paystack::RefundStatus) -> Self {
        use laravel_paystack::RefundStatus as S;
        match status {
            S::Pending | S::Processing => Self::Pending,
            S::Processed => Self::Completed,
            S::Failed => Self::Failed,
            S::Other(other) => Self::Other(other),
        }
    }
}

#[cfg(feature = "flutterwave")]
impl From<laravel_flutterwave::RefundStatus> for RefundStatus {
    fn from(status: laravel_flutterwave::RefundStatus) -> Self {
        use laravel_flutterwave::RefundStatus as S;
        match status {
            S::Pending | S::Processing => Self::Pending,
            S::Completed => Self::Completed,
            S::Other(other) => Self::Other(other),
            // The enum is non-exhaustive; keep new states visible rather than guessing.
            other => Self::Other(format!("{other:?}").to_ascii_lowercase()),
        }
    }
}
