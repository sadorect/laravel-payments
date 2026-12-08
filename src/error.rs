//! Errors.
//!
//! Each gateway crate's error is mapped to one of these variants, so the HTTP status the
//! framework renders (402 for an unpaid order, 422 for bad input, 503 when the gateway is down)
//! is the same whichever gateway was used. The framework reads the status from the outermost
//! error only, which is why the gateway errors are mapped rather than wrapped.

use laravel::errors::Status;

use crate::{Currency, Gateway, Money, MoneyError, PaymentStatus};

/// A payment request failed, or its result can't be trusted.
#[derive(Debug, thiserror::Error, Status)]
#[non_exhaustive]
pub enum PaymentsError {
    /// The gateway couldn't be reached, or timed out.
    #[error("{0} couldn't be reached")]
    #[status(503)]
    Unavailable(Gateway),

    /// The gateway refused the request or sent a response that couldn't be read.
    #[error("{gateway} rejected the request: {message}")]
    #[status(502)]
    Rejected {
        /// The gateway.
        gateway: Gateway,
        /// What it reported, without secrets.
        message: String,
    },

    /// The request is invalid: a bad reference, email, URL, amount or refund.
    #[error("{0}")]
    #[status(422)]
    Invalid(String),

    /// The gateway doesn't charge in this currency.
    #[error("{gateway} does not support {currency}")]
    #[status(422)]
    UnsupportedCurrency {
        /// The gateway.
        gateway: Gateway,
        /// The currency.
        currency: Currency,
    },

    /// The payment isn't paid.
    #[error("the payment {reference} isn't paid (status: {status:?})")]
    #[status(402)]
    NotPaid {
        /// Your reference.
        reference: String,
        /// Its state.
        status: PaymentStatus,
    },

    /// The payment was paid, but not the amount or currency expected.
    #[error("the payment {reference} paid {paid}, but {expected} was expected")]
    #[status(402)]
    AmountMismatch {
        /// Your reference.
        reference: String,
        /// What your order expects.
        expected: Money,
        /// What was paid.
        paid: Money,
    },

    /// The gateway has no payment with this reference.
    #[error("{gateway} has no payment {reference}")]
    #[status(404)]
    NotFound {
        /// The gateway.
        gateway: Gateway,
        /// The reference looked up.
        reference: String,
    },

    /// The gateway's feature is switched off in configuration, such as transfers.
    #[error("{gateway}: {message}")]
    #[status(403)]
    Disabled {
        /// The gateway.
        gateway: Gateway,
        /// What is disabled.
        message: String,
    },

    /// The gateway isn't available in this application: its Cargo feature is off, or its
    /// service provider isn't registered.
    #[error("the {0} gateway isn't enabled; enable the `{0}` feature and register its service provider")]
    #[status(500)]
    NotConfigured(Gateway),

    /// A configuration value is wrong, such as a missing callback URL.
    #[error("{0}")]
    #[status(500)]
    Configuration(String),

    /// The gateway crate reported an error this crate doesn't map yet.
    #[error("{gateway}: {message}")]
    #[status(500)]
    Other {
        /// The gateway.
        gateway: Gateway,
        /// What it reported.
        message: String,
    },
}

impl From<MoneyError> for PaymentsError {
    fn from(error: MoneyError) -> Self {
        Self::Invalid(format!("the amount is invalid: {error}"))
    }
}

#[cfg(feature = "paystack")]
impl From<laravel_paystack::PaystackError> for PaymentsError {
    fn from(error: laravel_paystack::PaystackError) -> Self {
        use laravel_paystack::PaystackError as E;
        let gateway = Gateway::Paystack;
        match error {
            E::Unavailable => Self::Unavailable(gateway),
            E::Api { .. } | E::InvalidResponse => Self::Rejected {
                gateway,
                message: error.to_string(),
            },
            E::NotPaid { reference, status } => Self::NotPaid {
                reference,
                status: status.into(),
            },
            E::AmountMismatch {
                reference,
                expected,
                paid,
            } => Self::AmountMismatch {
                reference,
                expected: expected.into(),
                paid: paid.into(),
            },
            E::TransfersDisabled => Self::Disabled {
                gateway,
                message: error.to_string(),
            },
            E::InvalidReference
            | E::InvalidEmail
            | E::InvalidCode { .. }
            | E::UnsupportedCurrency { .. }
            | E::RefundExceedsPayment { .. }
            | E::TransferLimitExceeded { .. }
            | E::InvalidAmount(_) => Self::Invalid(error.to_string()),
            other => Self::Other {
                gateway,
                message: other.to_string(),
            },
        }
    }
}

#[cfg(feature = "flutterwave")]
impl From<laravel_flutterwave::FlutterwaveError> for PaymentsError {
    fn from(error: laravel_flutterwave::FlutterwaveError) -> Self {
        use laravel_flutterwave::FlutterwaveError as E;
        let gateway = Gateway::Flutterwave;
        match error {
            E::Unavailable => Self::Unavailable(gateway),
            E::Api { .. } | E::InvalidResponse => Self::Rejected {
                gateway,
                message: error.to_string(),
            },
            E::NotPaid { reference, status } => Self::NotPaid {
                reference,
                status: status.into(),
            },
            E::AmountMismatch {
                reference,
                expected,
                paid,
            } => Self::AmountMismatch {
                reference,
                expected: expected.into(),
                paid: paid.into(),
            },
            E::TransactionNotFound(reference) => Self::NotFound { gateway, reference },
            E::TransfersDisabled => Self::Disabled {
                gateway,
                message: error.to_string(),
            },
            E::InvalidReference
            | E::InvalidEmail
            | E::InvalidRedirectUrl
            | E::InvalidField(_)
            | E::RefundExceedsPayment { .. }
            | E::RefundBelowMinimum { .. }
            | E::TransferLimitExceeded { .. }
            | E::InvalidAmount(_) => Self::Invalid(error.to_string()),
            E::MissingPublicKey => Self::Configuration(error.to_string()),
            other => Self::Other {
                gateway,
                message: other.to_string(),
            },
        }
    }
}
