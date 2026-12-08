//! One payments API for [Laravel Rust](https://github.com/laravel/rust-framework), over
//! [`laravel-paystack`](https://crates.io/crates/laravel-paystack) and
//! [`laravel-flutterwave`](https://crates.io/crates/laravel-flutterwave).
//!
//! - **Checkout:** [`Payments::checkout`] starts a payment on the chosen gateway's hosted
//!   checkout; [`Payments::verify_payment`] confirms it on your server.
//! - **Refunds:** [`Payments::refund`], in full or in part, by your own reference on either
//!   gateway.
//! - **Events:** each gateway crate verifies its webhooks; this crate turns their events into
//!   [`PaymentSucceeded`], [`PaymentFailed`] and [`RefundUpdated`].
//! - **Money:** [`Money`] holds integer subunits and converts to each gateway's own type,
//!   refusing currencies the gateway doesn't charge in.
//! - **Everything else** (transfers, splits, subscriptions, saved cards) stays on the gateway
//!   clients, reachable with [`Payments::paystack`] and [`Payments::flutterwave`].
//!
//! Enable gateways with Cargo features (`paystack`, `flutterwave`) and register the providers:
//!
//! ```ignore
//! Application::configure()
//!     .with_providers(|providers| {
//!         providers.add(laravel_paystack::PaystackServiceProvider);
//!         providers.add(laravel_flutterwave::FlutterwaveServiceProvider);
//!         providers.add(laravel_payments::PaymentsServiceProvider);
//!     })
//! ```

#[cfg(not(any(feature = "paystack", feature = "flutterwave")))]
compile_error!("enable at least one gateway feature of laravel-payments: `paystack` or `flutterwave`");

mod client;
mod config;
mod error;
mod events;
mod gateway;
mod money;
mod payment;
mod provider;
mod status;

pub use client::Payments;
pub use config::PaymentsConfig;
pub use error::PaymentsError;
pub use events::{PaymentFailed, PaymentSucceeded, RefundUpdated};
pub use gateway::Gateway;
pub use money::{Currency, Money, MoneyError};
pub use payment::{Checkout, CheckoutSession, Payment, Refund, RefundRequest};
pub use provider::PaymentsServiceProvider;
pub use status::{PaymentStatus, RefundStatus};

#[cfg(feature = "flutterwave")]
pub use laravel_flutterwave;
#[cfg(feature = "paystack")]
pub use laravel_paystack;
