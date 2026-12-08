//! The service provider that wires the package into an application.

use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;

use crate::{Payments, PaymentsConfig};

/// Registers the `PAYMENTS_*` config section, the [`Payments`] client and the listeners that turn
/// each gateway's webhook events into [`PaymentSucceeded`](crate::PaymentSucceeded),
/// [`PaymentFailed`](crate::PaymentFailed) and [`RefundUpdated`](crate::RefundUpdated).
///
/// Register each enabled gateway's own provider too, such as
/// `laravel_paystack::PaystackServiceProvider`: it owns the keys and the webhook route.
pub struct PaymentsServiceProvider;

impl ServiceProvider for PaymentsServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.singleton(async |app| build(&app).await);

        #[cfg(feature = "paystack")]
        app.events()
            .listen(crate::events::paystack_charge)
            .listen(crate::events::paystack_refund);
        #[cfg(feature = "flutterwave")]
        app.events()
            .listen(crate::events::flutterwave_charge)
            .listen(crate::events::flutterwave_failure);
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        // Build the client now, so a missing gateway provider or bad setting fails at startup
        // rather than at the first checkout. Messages name variables, never their values.
        build(app).await.map(drop)
    }
}

async fn build(app: &Container) -> laravel::Result<Payments> {
    let config = app.config().section::<PaymentsConfig>();
    let default = config
        .default_gateway()
        .map_err(|message| laravel::abort_with(500, message))?;
    let mut payments = Payments::new(default);

    if let Some(url) = config.callback_url() {
        crate::payment::validate_url(url)
            .map_err(|_| laravel::abort_with(500, "PAYMENTS_CALLBACK_URL must be an absolute http or https URL."))?;
        payments = payments.with_callback_url(url);
    }

    #[cfg(feature = "paystack")]
    {
        let paystack = app.resolve::<laravel_paystack::Paystack>().await.map_err(|_| {
            laravel::abort_with(
                500,
                "laravel-payments' `paystack` feature is on: register laravel_paystack::PaystackServiceProvider.",
            )
        })?;
        payments = payments.with_paystack(paystack);
    }

    #[cfg(feature = "flutterwave")]
    {
        let flutterwave = app.resolve::<laravel_flutterwave::Flutterwave>().await.map_err(|_| {
            laravel::abort_with(
                500,
                "laravel-payments' `flutterwave` feature is on: register laravel_flutterwave::FlutterwaveServiceProvider.",
            )
        })?;
        payments = payments.with_flutterwave(flutterwave);
    }

    Ok(payments)
}
