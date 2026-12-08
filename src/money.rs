//! Gateway-neutral money.
//!
//! Amounts are held in the currency's subunit (kobo, cents, ...) as an integer, like in both
//! gateway crates, so no floating point is ever involved. Converting to a gateway's own `Money`
//! fails when that gateway doesn't charge in the currency.

use serde::{Deserialize, Serialize};

/// A currency at least one gateway charges in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
#[non_exhaustive]
pub enum Currency {
    /// Nigerian naira. Subunit: kobo.
    Ngn,
    /// Ghanaian cedi. Subunit: pesewa.
    Ghs,
    /// Kenyan shilling. Subunit: cent.
    Kes,
    /// South African rand. Subunit: cent.
    Zar,
    /// US dollar. Subunit: cent.
    Usd,
    /// Euro. Subunit: cent.
    Eur,
    /// Pound sterling. Subunit: penny.
    Gbp,
    /// Tanzanian shilling. Subunit: cent.
    Tzs,
    /// Egyptian pound. Subunit: piastre.
    Egp,
    /// Zambian kwacha. Subunit: ngwee.
    Zmw,
    /// Malawian kwacha. Subunit: tambala.
    Mwk,
    /// Ugandan shilling. No subunit.
    Ugx,
    /// Rwandan franc. No subunit.
    Rwf,
    /// Central African CFA franc. No subunit.
    Xaf,
    /// West African CFA franc. No subunit.
    Xof,
}

/// Every currency, with its ISO 4217 code and number of decimal places.
const CURRENCIES: &[(Currency, &str, u32)] = &[
    (Currency::Ngn, "NGN", 2),
    (Currency::Ghs, "GHS", 2),
    (Currency::Kes, "KES", 2),
    (Currency::Zar, "ZAR", 2),
    (Currency::Usd, "USD", 2),
    (Currency::Eur, "EUR", 2),
    (Currency::Gbp, "GBP", 2),
    (Currency::Tzs, "TZS", 2),
    (Currency::Egp, "EGP", 2),
    (Currency::Zmw, "ZMW", 2),
    (Currency::Mwk, "MWK", 2),
    (Currency::Ugx, "UGX", 0),
    (Currency::Rwf, "RWF", 0),
    (Currency::Xaf, "XAF", 0),
    (Currency::Xof, "XOF", 0),
];

impl Currency {
    fn entry(self) -> (Currency, &'static str, u32) {
        *CURRENCIES
            .iter()
            .find(|(currency, _, _)| *currency == self)
            .expect("every currency is listed")
    }

    /// The ISO 4217 code, such as `NGN`.
    #[must_use]
    pub fn code(self) -> &'static str {
        self.entry().1
    }

    /// The number of decimal places: 2, or 0 for currencies without a subunit.
    #[must_use]
    pub fn decimals(self) -> u32 {
        self.entry().2
    }

    /// The number of subunits in one main unit: 100, or 1.
    #[must_use]
    pub fn subunits_per_unit(self) -> u64 {
        10_u64.pow(self.decimals())
    }

    /// The currency with an ISO 4217 code, in any case.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        CURRENCIES
            .iter()
            .find(|(_, known, _)| known.eq_ignore_ascii_case(code.trim()))
            .map(|(currency, _, _)| *currency)
    }
}

impl std::fmt::Display for Currency {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

/// An amount couldn't be built or combined.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum MoneyError {
    /// The amount is too large to hold.
    #[error("amount is too large")]
    Overflow,
    /// The text isn't an amount, or has more decimal places than the currency allows.
    #[error("`{0}` is not a valid amount")]
    Invalid(String),
    /// Two amounts in different currencies were combined.
    #[error("cannot combine {0} and {1}")]
    CurrencyMismatch(Currency, Currency),
}

/// An amount of money in a specific currency, stored in the currency's subunit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Money {
    subunits: u64,
    currency: Currency,
}

impl Money {
    /// An amount given in the subunit (kobo, pesewas or cents).
    #[must_use]
    pub const fn subunit(subunits: u64, currency: Currency) -> Self {
        Self { subunits, currency }
    }

    /// An amount given in whole main units (naira, dollars, ...).
    pub fn major(units: u64, currency: Currency) -> Result<Self, MoneyError> {
        units
            .checked_mul(currency.subunits_per_unit())
            .map(|subunits| Self::subunit(subunits, currency))
            .ok_or(MoneyError::Overflow)
    }

    /// An amount written in main units, such as `100.50`.
    pub fn parse_major(text: &str, currency: Currency) -> Result<Self, MoneyError> {
        let invalid = || MoneyError::Invalid(text.to_owned());
        let trimmed = text.trim();
        let (whole, fraction) = trimmed.split_once('.').unwrap_or((trimmed, ""));
        let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        let decimals = currency.decimals() as usize;
        if whole.is_empty() || !digits(whole) || !digits(fraction) || fraction.len() > decimals {
            return Err(invalid());
        }
        if trimmed.ends_with('.') {
            return Err(invalid());
        }
        let whole: u64 = whole.parse().map_err(|_| MoneyError::Overflow)?;
        let fraction: u64 = if fraction.is_empty() {
            0
        } else {
            let padded = format!("{fraction:0<decimals$}");
            padded.parse().map_err(|_| invalid())?
        };
        Self::major(whole, currency)?.checked_add(Self::subunit(fraction, currency))
    }

    /// The amount in the currency's subunit.
    #[must_use]
    pub const fn subunits(self) -> u64 {
        self.subunits
    }

    /// The currency.
    #[must_use]
    pub const fn currency(self) -> Currency {
        self.currency
    }

    /// Whether the amount is zero.
    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.subunits == 0
    }

    /// The sum of two amounts in the same currency.
    pub fn checked_add(self, other: Self) -> Result<Self, MoneyError> {
        self.same_currency(other)?;
        self.subunits
            .checked_add(other.subunits)
            .map(|subunits| Self::subunit(subunits, self.currency))
            .ok_or(MoneyError::Overflow)
    }

    /// The difference of two amounts in the same currency, or `None` if it would be negative.
    pub fn checked_sub(self, other: Self) -> Result<Option<Self>, MoneyError> {
        self.same_currency(other)?;
        Ok(self
            .subunits
            .checked_sub(other.subunits)
            .map(|subunits| Self::subunit(subunits, self.currency)))
    }

    fn same_currency(self, other: Self) -> Result<(), MoneyError> {
        if self.currency == other.currency {
            Ok(())
        } else {
            Err(MoneyError::CurrencyMismatch(self.currency, other.currency))
        }
    }
}

impl std::fmt::Display for Money {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let per_unit = self.currency.subunits_per_unit();
        let decimals = self.currency.decimals() as usize;
        let whole = self.subunits / per_unit;
        if decimals == 0 {
            write!(f, "{} {whole}", self.currency)
        } else {
            write!(f, "{} {whole}.{:0decimals$}", self.currency, self.subunits % per_unit)
        }
    }
}

/// Conversions to and from a gateway crate's `Money`, matched by currency code.
macro_rules! gateway_money {
    ($feature:literal, $krate:ident, $gateway:ident) => {
        #[cfg(feature = $feature)]
        impl From<$krate::Money> for Money {
            fn from(money: $krate::Money) -> Self {
                let currency = Currency::from_code(money.currency().code()).expect(concat!(
                    "every ",
                    $feature,
                    " currency is a laravel-payments currency"
                ));
                Self::subunit(money.subunits(), currency)
            }
        }

        #[cfg(feature = $feature)]
        impl TryFrom<Money> for $krate::Money {
            type Error = crate::PaymentsError;

            fn try_from(money: Money) -> Result<Self, Self::Error> {
                let unsupported = || crate::PaymentsError::UnsupportedCurrency {
                    gateway: crate::Gateway::$gateway,
                    currency: money.currency(),
                };
                let currency: $krate::Currency =
                    serde_json::from_value(serde_json::Value::from(money.currency().code()))
                        .map_err(|_| unsupported())?;
                Ok(Self::subunit(money.subunits(), currency))
            }
        }
    };
}

gateway_money!("paystack", laravel_paystack, Paystack);
gateway_money!("flutterwave", laravel_flutterwave, Flutterwave);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_main_units_exactly() {
        assert_eq!(
            Money::parse_major("100.5", Currency::Ngn),
            Ok(Money::subunit(10_050, Currency::Ngn))
        );
        assert_eq!(
            Money::parse_major("7", Currency::Ugx),
            Ok(Money::subunit(7, Currency::Ugx))
        );
        assert!(Money::parse_major("1.005", Currency::Ngn).is_err());
        assert!(Money::parse_major("1.5", Currency::Ugx).is_err());
        assert!(Money::parse_major("-1", Currency::Ngn).is_err());
        assert!(Money::parse_major("1.", Currency::Ngn).is_err());
    }

    #[test]
    fn refuses_mixed_currencies() {
        let naira = Money::subunit(1, Currency::Ngn);
        let cedi = Money::subunit(1, Currency::Ghs);
        assert_eq!(
            naira.checked_add(cedi),
            Err(MoneyError::CurrencyMismatch(Currency::Ngn, Currency::Ghs))
        );
    }

    #[test]
    fn displays_in_main_units() {
        assert_eq!(Money::subunit(10_050, Currency::Ngn).to_string(), "NGN 100.50");
        assert_eq!(Money::subunit(500, Currency::Xof).to_string(), "XOF 500");
    }

    #[cfg(feature = "paystack")]
    #[test]
    fn paystack_refuses_currencies_it_does_not_charge_in() {
        let euros = Money::subunit(100, Currency::Eur);
        assert!(laravel_paystack::Money::try_from(euros).is_err());
        let naira = Money::subunit(100, Currency::Ngn);
        let converted = laravel_paystack::Money::try_from(naira).unwrap();
        assert_eq!(Money::from(converted), naira);
    }

    #[cfg(feature = "flutterwave")]
    #[test]
    fn flutterwave_round_trips_every_currency() {
        for (currency, _, _) in CURRENCIES {
            let money = Money::subunit(12_345, *currency);
            let converted = laravel_flutterwave::Money::try_from(money).unwrap();
            assert_eq!(Money::from(converted), money);
        }
    }
}
