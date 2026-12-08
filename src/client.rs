//! The [`Payments`] client.

#[cfg(any(feature = "paystack", feature = "flutterwave"))]
use std::sync::Arc;

use crate::payment::validate_url;
use crate::{Checkout, CheckoutSession, Gateway, Money, Payment, PaymentsError, Refund, RefundRequest};

/// One client for every enabled gateway.
///
/// Resolve it from the container (`Inject<Payments>`) once [`PaymentsServiceProvider`] and each
/// gateway's own provider are registered. Cloning is cheap: the gateway clients are shared.
///
/// [`PaymentsServiceProvider`]: crate::PaymentsServiceProvider
#[derive(Clone)]
pub struct Payments {
    default: Gateway,
    callback_url: Option<String>,
    #[cfg(feature = "paystack")]
    paystack: Option<Arc<laravel_paystack::Paystack>>,
    #[cfg(feature = "flutterwave")]
    flutterwave: Option<Arc<laravel_flutterwave::Flutterwave>>,
}

impl std::fmt::Debug for Payments {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The gateway clients hold secret keys, so only say which are present.
        let enabled: Vec<Gateway> = Gateway::ALL.into_iter().filter(|g| self.has(*g)).collect();
        f.debug_struct("Payments")
            .field("default", &self.default)
            .field("callback_url", &self.callback_url)
            .field("gateways", &enabled)
            .finish_non_exhaustive()
    }
}

impl Payments {
    /// A client with no gateways yet, using `default` when a checkout doesn't pick one.
    #[must_use]
    pub const fn new(default: Gateway) -> Self {
        Self {
            default,
            callback_url: None,
            #[cfg(feature = "paystack")]
            paystack: None,
            #[cfg(feature = "flutterwave")]
            flutterwave: None,
        }
    }

    /// Send customers here after checkout when a [`Checkout`] doesn't set its own URL.
    #[must_use]
    pub fn with_callback_url(mut self, url: impl Into<String>) -> Self {
        self.callback_url = Some(url.into());
        self
    }

    /// Add the Paystack client.
    #[cfg(feature = "paystack")]
    #[must_use]
    pub fn with_paystack(mut self, paystack: Arc<laravel_paystack::Paystack>) -> Self {
        self.paystack = Some(paystack);
        self
    }

    /// Add the Flutterwave client.
    #[cfg(feature = "flutterwave")]
    #[must_use]
    pub fn with_flutterwave(mut self, flutterwave: Arc<laravel_flutterwave::Flutterwave>) -> Self {
        self.flutterwave = Some(flutterwave);
        self
    }

    /// The gateway used when a checkout doesn't pick one.
    #[must_use]
    pub const fn default_gateway(&self) -> Gateway {
        self.default
    }

    /// Whether a gateway is available.
    #[must_use]
    pub fn has(&self, gateway: Gateway) -> bool {
        match gateway {
            #[cfg(feature = "paystack")]
            Gateway::Paystack => self.paystack.is_some(),
            #[cfg(feature = "flutterwave")]
            Gateway::Flutterwave => self.flutterwave.is_some(),
            #[allow(unreachable_patterns)]
            _ => false,
        }
    }

    /// The Paystack client, for what this crate doesn't wrap: transfers, splits, plans and
    /// subscriptions.
    #[cfg(feature = "paystack")]
    pub fn paystack(&self) -> Result<&laravel_paystack::Paystack, PaymentsError> {
        self.paystack
            .as_deref()
            .ok_or(PaymentsError::NotConfigured(Gateway::Paystack))
    }

    /// The Flutterwave client, for what this crate doesn't wrap: transfers, splits, plans,
    /// subscriptions and saved cards.
    #[cfg(feature = "flutterwave")]
    pub fn flutterwave(&self) -> Result<&laravel_flutterwave::Flutterwave, PaymentsError> {
        self.flutterwave
            .as_deref()
            .ok_or(PaymentsError::NotConfigured(Gateway::Flutterwave))
    }

    fn ensure_currency(gateway: Gateway, amount: Money) -> Result<(), PaymentsError> {
        if gateway.supports_currency(amount.currency()) {
            Ok(())
        } else {
            Err(PaymentsError::UnsupportedCurrency {
                gateway,
                currency: amount.currency(),
            })
        }
    }

    /// Start a payment on the gateway's hosted checkout, and get the URL to send the customer to.
    ///
    /// Nothing is paid yet: after the customer comes back, call [`Payments::verify_payment`], or
    /// wait for the [`PaymentSucceeded`](crate::PaymentSucceeded) event.
    pub async fn checkout(&self, checkout: Checkout) -> Result<CheckoutSession, PaymentsError> {
        checkout.validate()?;
        let gateway = checkout.gateway.unwrap_or(self.default);
        Self::ensure_currency(gateway, checkout.amount)?;
        let callback_url = checkout.callback_url.clone().or_else(|| self.callback_url.clone());
        if let Some(url) = &callback_url {
            validate_url(url)?;
        }

        match gateway {
            #[cfg(feature = "paystack")]
            Gateway::Paystack => {
                let mut request =
                    laravel_paystack::InitializeTransaction::new(checkout.email, checkout.amount.try_into()?)
                        .reference(checkout.reference);
                if let Some(url) = callback_url {
                    request = request.callback_url(url);
                }
                if let Some(metadata) = checkout.metadata {
                    request = request.metadata(metadata);
                }
                let started = self.paystack()?.initialize(request).await?;
                Ok(CheckoutSession {
                    gateway,
                    url: started.authorization_url,
                    reference: started.reference,
                })
            }
            #[cfg(feature = "flutterwave")]
            Gateway::Flutterwave => {
                let callback_url = callback_url.ok_or_else(|| {
                    PaymentsError::Configuration(
                        "Flutterwave needs a callback URL: set PAYMENTS_CALLBACK_URL or call Checkout::callback_url"
                            .into(),
                    )
                })?;
                let mut request = laravel_flutterwave::InitializePayment::new(
                    checkout.reference,
                    checkout.email,
                    checkout.amount.try_into()?,
                    callback_url,
                );
                if let Some(name) = checkout.customer_name {
                    request = request.customer_name(name);
                }
                if let Some(metadata) = checkout.metadata {
                    request = request.meta(metadata);
                }
                let link = self.flutterwave()?.initialize(request).await?;
                Ok(CheckoutSession {
                    gateway,
                    url: link.link,
                    reference: link.reference,
                })
            }
            #[allow(unreachable_patterns)]
            _ => Err(PaymentsError::NotConfigured(gateway)),
        }
    }

    /// Look up a payment by your reference, whatever its state.
    ///
    /// The result is the gateway API's answer, not the customer's redirect, so it can be trusted.
    pub async fn verify(&self, gateway: Gateway, reference: &str) -> Result<Payment, PaymentsError> {
        crate::payment::validate_reference(reference)?;
        let payment: Payment = match gateway {
            #[cfg(feature = "paystack")]
            Gateway::Paystack => self.paystack()?.verify(reference).await?.into(),
            #[cfg(feature = "flutterwave")]
            Gateway::Flutterwave => self.flutterwave()?.verify_by_reference(reference).await?.into(),
            #[allow(unreachable_patterns)]
            _ => return Err(PaymentsError::NotConfigured(gateway)),
        };

        // The gateway looked it up by this reference; refuse anything else it might return.
        if payment.reference != reference {
            tracing::warn!(%gateway, "A gateway returned a payment for a different reference");
            return Err(PaymentsError::Rejected {
                gateway,
                message: "the payment returned has a different reference".into(),
            });
        }
        Ok(payment)
    }

    /// Verify that the payment with your reference was paid in full, in the expected currency.
    ///
    /// Run this before fulfilling an order, with the gateway, reference and amount from your own
    /// database. The redirect back from checkout can be forged.
    pub async fn verify_payment(
        &self,
        gateway: Gateway,
        reference: &str,
        expected: Money,
    ) -> Result<Payment, PaymentsError> {
        let payment = self.verify(gateway, reference).await?;
        payment.ensure_paid(expected)?;
        Ok(payment)
    }

    /// Refund a payment, in full or in part.
    ///
    /// Each gateway crate checks the payment first, and refuses to refund an unpaid payment, more
    /// than was paid, or a different currency.
    pub async fn refund(&self, gateway: Gateway, refund: RefundRequest) -> Result<Refund, PaymentsError> {
        refund.validate()?;
        if let Some(amount) = refund.amount {
            Self::ensure_currency(gateway, amount)?;
        }

        match gateway {
            #[cfg(feature = "paystack")]
            Gateway::Paystack => {
                let mut request = match refund.amount {
                    Some(amount) => laravel_paystack::CreateRefund::partial(refund.reference, amount.try_into()?),
                    None => laravel_paystack::CreateRefund::full(refund.reference),
                };
                if let Some(reason) = refund.reason {
                    request = request.merchant_note(reason);
                }
                Ok(self.paystack()?.refund(request).await?.into())
            }
            #[cfg(feature = "flutterwave")]
            Gateway::Flutterwave => {
                // Flutterwave refunds by its own transaction id: find it from the reference.
                let flutterwave = self.flutterwave()?;
                let transaction = flutterwave.verify_by_reference(&refund.reference).await?;
                if transaction.reference != refund.reference {
                    return Err(PaymentsError::Rejected {
                        gateway,
                        message: "the payment returned has a different reference".into(),
                    });
                }
                let mut request = match refund.amount {
                    Some(amount) => laravel_flutterwave::CreateRefund::partial(transaction.id, amount.try_into()?),
                    None => laravel_flutterwave::CreateRefund::full(transaction.id),
                };
                if let Some(reason) = refund.reason {
                    request = request.comments(reason);
                }
                let done = flutterwave.refund(request).await?;
                Ok(Refund {
                    gateway,
                    id: done.id.to_string(),
                    amount: done.amount.into(),
                    status: done.status.into(),
                    reference: Some(refund.reference),
                })
            }
            #[allow(unreachable_patterns)]
            _ => Err(PaymentsError::NotConfigured(gateway)),
        }
    }
}
