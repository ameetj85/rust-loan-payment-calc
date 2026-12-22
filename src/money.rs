//! Exact currency arithmetic.
//!
//! All schedule math is done in whole cents (`i64`) so that rounding happens
//! exactly once per period, the way a real lender's ledger works, and totals
//! always reconcile to the penny. Floating point is only used for rates and for
//! the closed-form payment formula, whose result is immediately rounded.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Sub, SubAssign};

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Money(i64);

impl Money {
    pub const ZERO: Money = Money(0);

    pub const fn from_cents(cents: i64) -> Self {
        Money(cents)
    }

    /// Converts a dollar amount, rounding half away from zero to the nearest cent.
    pub fn from_dollars(dollars: f64) -> Self {
        if dollars.is_finite() {
            Money((dollars * 100.0).round() as i64)
        } else {
            Money::ZERO
        }
    }

    pub const fn cents(self) -> i64 {
        self.0
    }

    pub fn dollars(self) -> f64 {
        self.0 as f64 / 100.0
    }

    pub const fn is_positive(self) -> bool {
        self.0 > 0
    }

    /// Multiplies by a (fractional) rate and rounds to the nearest cent.
    pub fn mul_rate(self, rate: f64) -> Money {
        Money((self.0 as f64 * rate).round() as i64)
    }

    /// Plain decimal representation without symbol or grouping, e.g. `1234.56`.
    /// Used for CSV so spreadsheets parse it as a number.
    pub fn plain(self) -> String {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        format!("{sign}{}.{:02}", abs / 100, abs % 100)
    }

    /// Whole-dollar display, e.g. `$300,000`.
    pub fn whole(self) -> String {
        let sign = if self.0 < 0 { "-" } else { "" };
        let dollars = (self.0.unsigned_abs() + 50) / 100;
        format!("{sign}${}", group_thousands(dollars))
    }

    /// Compact display for chart axes, e.g. `$1.2M`, `$350k`.
    pub fn compact(dollars: f64) -> String {
        let abs = dollars.abs();
        let sign = if dollars < 0.0 { "-" } else { "" };
        if abs >= 1_000_000.0 {
            format!("{sign}${:.1}M", abs / 1_000_000.0)
        } else if abs >= 1_000.0 {
            format!("{sign}${:.0}k", abs / 1_000.0)
        } else {
            format!("{sign}${abs:.0}")
        }
    }
}

fn group_thousands(mut n: u64) -> String {
    if n == 0 {
        return "0".to_string();
    }
    let mut groups = Vec::new();
    while n > 0 {
        groups.push(n % 1000);
        n /= 1000;
    }
    let mut out = groups.pop().unwrap().to_string();
    for g in groups.iter().rev() {
        out.push_str(&format!(",{g:03}"));
    }
    out
}

impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        write!(f, "{sign}${}.{:02}", group_thousands(abs / 100), abs % 100)
    }
}

impl Add for Money {
    type Output = Money;
    fn add(self, rhs: Money) -> Money {
        Money(self.0 + rhs.0)
    }
}

impl Sub for Money {
    type Output = Money;
    fn sub(self, rhs: Money) -> Money {
        Money(self.0 - rhs.0)
    }
}

impl AddAssign for Money {
    fn add_assign(&mut self, rhs: Money) {
        self.0 += rhs.0;
    }
}

impl SubAssign for Money {
    fn sub_assign(&mut self, rhs: Money) {
        self.0 -= rhs.0;
    }
}

impl Sum for Money {
    fn sum<I: Iterator<Item = Money>>(iter: I) -> Money {
        iter.fold(Money::ZERO, Add::add)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_with_grouping() {
        assert_eq!(Money::from_cents(123_456_789).to_string(), "$1,234,567.89");
        assert_eq!(Money::from_cents(5).to_string(), "$0.05");
        assert_eq!(Money::from_cents(-100_000).to_string(), "-$1,000.00");
        assert_eq!(Money::from_cents(100_000).plain(), "1000.00");
        assert_eq!(Money::from_dollars(299_999.5).whole(), "$300,000");
    }

    #[test]
    fn rounds_to_nearest_cent() {
        assert_eq!(Money::from_dollars(10.006).cents(), 1001);
        assert_eq!(Money::from_dollars(10.004).cents(), 1000);
        assert_eq!(Money::from_cents(100_000).mul_rate(0.065 / 12.0).cents(), 542);
        assert_eq!(Money::from_dollars(f64::NAN), Money::ZERO);
    }
}
