//! The `PAYMENTS_*` configuration section.

use laravel::config::Section;

/// Settings for `laravel-payments`, read from `PAYMENTS_*` environment variables.
///
/// | Variable | Default | Meaning |
/// | --- | --- | --- |
/// | `PAYMENTS_GATEWAY` | the only enabled gateway | The default gateway: `paystack` or `flutterwave` |
/// | `PAYMENTS_CALLBACK_URL` | none | Where customers return after checkout; Flutterwave requires one |
///
/// Each gateway keeps its own section (`PAYSTACK_*`, `FLUTTERWAVE_*`) for keys and webhooks.
#[derive(Debug, Clone, Section)]
pub struct PaymentsConfig {
    /// The default gateway's name.
    #[env("PAYMENTS_GATEWAY")]
    pub gateway: Option<String>,

    /// The default callback URL.
    #[env("PAYMENTS_CALLBACK_URL")]
    pub callback_url: Option<String>,
}

impl PaymentsConfig {
    /// The default gateway: `PAYMENTS_GATEWAY`, or the only gateway whose feature is enabled.
    pub fn default_gateway(&self) -> Result<crate::Gateway, String> {
        if let Some(name) = self.gateway.as_deref().map(str::trim).filter(|name| !name.is_empty()) {
            let gateway: crate::Gateway = name.parse()?;
            return if gateway.is_enabled() {
                Ok(gateway)
            } else {
                Err(format!(
                    "PAYMENTS_GATEWAY is `{gateway}`, but laravel-payments was built without its `{gateway}` feature"
                ))
            };
        }

        let mut enabled = crate::Gateway::ALL.into_iter().filter(|gateway| gateway.is_enabled());
        match (enabled.next(), enabled.next()) {
            (Some(only), None) => Ok(only),
            (Some(_), Some(_)) => Err("set PAYMENTS_GATEWAY to `paystack` or `flutterwave`: both are enabled".into()),
            (None, _) => Err("enable a gateway feature of laravel-payments: `paystack` or `flutterwave`".into()),
        }
    }

    /// The callback URL, if one is set.
    #[must_use]
    pub fn callback_url(&self) -> Option<&str> {
        self.callback_url
            .as_deref()
            .map(str::trim)
            .filter(|url| !url.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Gateway;

    fn config(gateway: Option<&str>) -> PaymentsConfig {
        PaymentsConfig {
            gateway: gateway.map(Into::into),
            callback_url: None,
        }
    }

    #[test]
    fn the_named_gateway_is_used_when_enabled() {
        #[cfg(feature = "paystack")]
        assert_eq!(config(Some(" Paystack ")).default_gateway(), Ok(Gateway::Paystack));
        #[cfg(not(feature = "paystack"))]
        assert!(config(Some("paystack")).default_gateway().is_err());
        assert!(config(Some("stripe")).default_gateway().is_err());
    }

    #[test]
    fn without_a_name_only_a_single_enabled_gateway_is_picked() {
        let picked = config(None).default_gateway();
        if cfg!(all(feature = "paystack", feature = "flutterwave")) {
            assert!(picked.is_err());
        } else {
            assert!(picked.clone().is_ok_and(Gateway::is_enabled));
        }
        assert_eq!(config(Some("")).default_gateway(), picked);
    }
}
