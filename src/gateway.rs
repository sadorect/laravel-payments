//! The gateways.

use serde::{Deserialize, Serialize};

use crate::Currency;

/// A payment gateway.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Gateway {
    /// Paystack, through `laravel-paystack`.
    Paystack,
    /// Flutterwave (v3 API), through `laravel-flutterwave`.
    Flutterwave,
}

impl Gateway {
    /// Every gateway, whether or not its feature is enabled.
    pub const ALL: [Self; 2] = [Self::Paystack, Self::Flutterwave];

    /// The name used in configuration, such as `paystack`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Paystack => "paystack",
            Self::Flutterwave => "flutterwave",
        }
    }

    /// Whether this crate was built with the gateway's feature.
    #[must_use]
    pub const fn is_enabled(self) -> bool {
        match self {
            Self::Paystack => cfg!(feature = "paystack"),
            Self::Flutterwave => cfg!(feature = "flutterwave"),
        }
    }

    /// Whether the gateway charges in a currency.
    #[must_use]
    pub const fn supports_currency(self, currency: Currency) -> bool {
        match self {
            Self::Paystack => matches!(
                currency,
                Currency::Ngn | Currency::Ghs | Currency::Kes | Currency::Zar | Currency::Usd
            ),
            Self::Flutterwave => true,
        }
    }
}

impl std::fmt::Display for Gateway {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl std::str::FromStr for Gateway {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|gateway| gateway.name().eq_ignore_ascii_case(name.trim()))
            .ok_or_else(|| format!("unknown payment gateway `{name}`"))
    }
}
