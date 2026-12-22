//! Loan scenario inputs.

use crate::Money;
use chrono::{Datelike, Days, Months, NaiveDate};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TermUnit {
    #[default]
    Years,
    Months,
}

/// How often payments are made.
///
/// "Accelerated" frequencies pay half (bi-weekly) or a quarter (weekly) of the
/// *monthly* payment each period. Because there are 26 bi-weekly periods a year,
/// that adds up to one extra monthly payment per year and pays the loan off early.
/// The plain bi-weekly/weekly options instead re-amortize the loan over the same
/// term with a smaller payment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Frequency {
    #[default]
    Monthly,
    SemiMonthly,
    BiWeekly,
    AcceleratedBiWeekly,
    Weekly,
    AcceleratedWeekly,
}

impl Frequency {
    pub const ALL: [Frequency; 6] = [
        Frequency::Monthly,
        Frequency::SemiMonthly,
        Frequency::BiWeekly,
        Frequency::AcceleratedBiWeekly,
        Frequency::Weekly,
        Frequency::AcceleratedWeekly,
    ];

    pub fn periods_per_year(self) -> u32 {
        match self {
            Frequency::Monthly => 12,
            Frequency::SemiMonthly => 24,
            Frequency::BiWeekly | Frequency::AcceleratedBiWeekly => 26,
            Frequency::Weekly | Frequency::AcceleratedWeekly => 52,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Frequency::Monthly => "Monthly",
            Frequency::SemiMonthly => "Semi-monthly (24/yr)",
            Frequency::BiWeekly => "Bi-weekly (26/yr)",
            Frequency::AcceleratedBiWeekly => "Accelerated bi-weekly",
            Frequency::Weekly => "Weekly (52/yr)",
            Frequency::AcceleratedWeekly => "Accelerated weekly",
        }
    }

    /// Short noun for "per ___" labels.
    pub fn period_noun(self) -> &'static str {
        match self {
            Frequency::Monthly => "month",
            Frequency::SemiMonthly => "half-month",
            Frequency::BiWeekly | Frequency::AcceleratedBiWeekly => "2 weeks",
            Frequency::Weekly | Frequency::AcceleratedWeekly => "week",
        }
    }

    /// Stable key used in share strings.
    pub fn key(self) -> &'static str {
        match self {
            Frequency::Monthly => "monthly",
            Frequency::SemiMonthly => "semimonthly",
            Frequency::BiWeekly => "biweekly",
            Frequency::AcceleratedBiWeekly => "accel-biweekly",
            Frequency::Weekly => "weekly",
            Frequency::AcceleratedWeekly => "accel-weekly",
        }
    }

    pub fn from_key(key: &str) -> Option<Frequency> {
        Frequency::ALL.into_iter().find(|f| f.key().eq_ignore_ascii_case(key))
    }

    /// For accelerated schedules, the fraction of the monthly payment paid each period.
    pub fn accelerated_divisor(self) -> Option<u32> {
        match self {
            Frequency::AcceleratedBiWeekly => Some(2),
            Frequency::AcceleratedWeekly => Some(4),
            _ => None,
        }
    }

    /// Calendar date of the payment at zero-based `index`, given the first payment date.
    pub fn payment_date(self, first: NaiveDate, index: u32) -> NaiveDate {
        let fallback = first;
        match self {
            Frequency::Monthly => first.checked_add_months(Months::new(index)),
            Frequency::SemiMonthly => {
                let month_start = first.with_day(1).unwrap_or(first);
                month_start
                    .checked_add_months(Months::new(index / 2))
                    .and_then(|d| if index.is_multiple_of(2) { Some(d) } else { d.with_day(15) })
            }
            Frequency::BiWeekly | Frequency::AcceleratedBiWeekly => {
                first.checked_add_days(Days::new(14 * u64::from(index)))
            }
            Frequency::Weekly | Frequency::AcceleratedWeekly => {
                first.checked_add_days(Days::new(7 * u64::from(index)))
            }
        }
        .unwrap_or(fallback)
    }
}

/// Optional "asset price" mode for mortgages and auto loans:
/// principal = price + sales tax − down payment − trade-in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AssetPricing {
    pub price: f64,
    pub down_payment: f64,
    pub trade_in: f64,
    /// Sales tax %, applied to (price − trade-in) as most US states do for vehicles.
    pub sales_tax_pct: f64,
}

impl Default for AssetPricing {
    fn default() -> Self {
        AssetPricing { price: 375_000.0, down_payment: 75_000.0, trade_in: 0.0, sales_tax_pct: 0.0 }
    }
}

impl AssetPricing {
    pub fn financed_amount(&self) -> f64 {
        let taxable = (self.price - self.trade_in).max(0.0);
        self.price + taxable * self.sales_tax_pct / 100.0 - self.down_payment - self.trade_in
    }

    /// Inverse of [`financed_amount`](Self::financed_amount): the asset price that
    /// produces `principal` with the current down payment, trade-in and tax.
    pub fn price_for_principal(&self, principal: f64) -> f64 {
        let t = self.sales_tax_pct / 100.0;
        (principal + self.down_payment + self.trade_in + t * self.trade_in) / (1.0 + t)
    }
}

/// Recurring non-loan costs (PITI / escrow). Entered as monthly amounts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecurringCosts {
    pub property_tax_monthly: f64,
    pub insurance_monthly: f64,
    pub hoa_monthly: f64,
    pub pmi_monthly: f64,
    /// Appraised value used for loan-to-value; when asset pricing is on, the price is used instead.
    pub property_value: f64,
    /// Drop PMI automatically once the balance reaches 78% of the original value
    /// (US Homeowners Protection Act automatic termination).
    pub pmi_auto_cancel: bool,
}

impl Default for RecurringCosts {
    fn default() -> Self {
        RecurringCosts {
            property_tax_monthly: 0.0,
            insurance_monthly: 0.0,
            hoa_monthly: 0.0,
            pmi_monthly: 0.0,
            property_value: 0.0,
            pmi_auto_cancel: true,
        }
    }
}

/// One-time costs paid at closing.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpfrontFees {
    /// Origination / lender fees. These are prepaid finance charges and raise the APR.
    pub lender_fees: f64,
    /// Discount points as a % of the principal (1 point = 1%). Also raise the APR.
    pub points_pct: f64,
    /// Third-party closing costs (title, appraisal, recording…). Count toward total cost, not APR.
    pub other_closing_costs: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LumpSum {
    /// 1-based payment number the lump sum is applied with.
    pub period: u32,
    pub amount: f64,
}

/// Everything needed to calculate one loan scenario.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoanInput {
    pub loan_amount: f64,
    pub use_asset_pricing: bool,
    pub asset: AssetPricing,
    pub annual_rate_pct: f64,
    pub term: u32,
    pub term_unit: TermUnit,
    pub frequency: Frequency,
    /// First payment month.
    pub start_year: i32,
    pub start_month: u32,
    /// Added to principal every period.
    pub extra_per_period: f64,
    pub lump_sums: Vec<LumpSum>,
    /// Include property tax, insurance, HOA and PMI in the outflow.
    pub include_recurring_costs: bool,
    pub costs: RecurringCosts,
    pub fees: UpfrontFees,
}

impl Default for LoanInput {
    fn default() -> Self {
        let next_month = chrono::Local::now()
            .date_naive()
            .with_day(1)
            .and_then(|d| d.checked_add_months(Months::new(1)))
            .unwrap_or_default();
        LoanInput {
            loan_amount: 300_000.0,
            use_asset_pricing: false,
            asset: AssetPricing::default(),
            annual_rate_pct: 6.5,
            term: 30,
            term_unit: TermUnit::Years,
            frequency: Frequency::Monthly,
            start_year: next_month.year(),
            start_month: next_month.month(),
            extra_per_period: 0.0,
            lump_sums: Vec::new(),
            include_recurring_costs: false,
            costs: RecurringCosts::default(),
            fees: UpfrontFees::default(),
        }
    }
}

impl LoanInput {
    /// The amount borrowed (P).
    pub fn principal(&self) -> f64 {
        if self.use_asset_pricing { self.asset.financed_amount() } else { self.loan_amount }
    }

    pub fn principal_money(&self) -> Money {
        Money::from_dollars(self.principal())
    }

    pub fn term_months(&self) -> u32 {
        match self.term_unit {
            TermUnit::Years => self.term.saturating_mul(12),
            TermUnit::Months => self.term,
        }
    }

    /// Interest rate per payment period, as a decimal.
    pub fn periodic_rate(&self) -> f64 {
        self.annual_rate_pct / 100.0 / f64::from(self.frequency.periods_per_year())
    }

    /// Number of payments (n) for the contractual term at the chosen frequency.
    pub fn scheduled_periods(&self) -> u32 {
        let n = f64::from(self.term_months()) * f64::from(self.frequency.periods_per_year()) / 12.0;
        (n.round() as u32).max(1)
    }

    pub fn first_payment_date(&self) -> NaiveDate {
        NaiveDate::from_ymd_opt(self.start_year, self.start_month.clamp(1, 12), 1)
            .unwrap_or_default()
    }

    pub fn has_extra_payments(&self) -> bool {
        self.extra_per_period > 0.0 || self.lump_sums.iter().any(|l| l.amount > 0.0)
    }

    pub fn property_value(&self) -> f64 {
        if self.use_asset_pricing { self.asset.price } else { self.costs.property_value }
    }

    /// Loan-to-value at origination, as a percentage, if a property value is known.
    pub fn initial_ltv_pct(&self) -> Option<f64> {
        let value = self.property_value();
        (value > 0.0).then(|| self.principal() / value * 100.0)
    }

    /// Prepaid finance charges (lender fees + points). These drive the APR.
    pub fn finance_charges(&self) -> Money {
        Money::from_dollars(self.fees.lender_fees + self.principal() * self.fees.points_pct / 100.0)
    }

    pub fn upfront_total(&self) -> Money {
        self.finance_charges() + Money::from_dollars(self.fees.other_closing_costs)
    }

    fn per_period(&self, monthly: f64) -> Money {
        if !self.include_recurring_costs {
            return Money::ZERO;
        }
        Money::from_dollars(monthly * 12.0 / f64::from(self.frequency.periods_per_year()))
    }

    /// Property tax + insurance + HOA for one payment period.
    pub fn escrow_per_period(&self) -> Money {
        let c = &self.costs;
        self.per_period(c.property_tax_monthly + c.insurance_monthly + c.hoa_monthly)
    }

    pub fn pmi_per_period(&self) -> Money {
        self.per_period(self.costs.pmi_monthly)
    }

    /// Monthly non-loan costs, used by the affordability solver.
    pub fn monthly_recurring_costs(&self) -> f64 {
        if !self.include_recurring_costs {
            return 0.0;
        }
        let c = &self.costs;
        c.property_tax_monthly + c.insurance_monthly + c.hoa_monthly + c.pmi_monthly
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_pricing_round_trips() {
        let a = AssetPricing { price: 40_000.0, down_payment: 5_000.0, trade_in: 8_000.0, sales_tax_pct: 7.0 };
        // taxable 32,000 → tax 2,240 → 40,000 + 2,240 − 5,000 − 8,000
        assert!((a.financed_amount() - 29_240.0).abs() < 1e-9);
        assert!((a.price_for_principal(29_240.0) - 40_000.0).abs() < 1e-6);
    }

    #[test]
    fn payment_dates_follow_frequency() {
        let first = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let d = |f: Frequency, i| f.payment_date(first, i).to_string();
        assert_eq!(d(Frequency::Monthly, 13), "2028-02-01");
        assert_eq!(d(Frequency::SemiMonthly, 3), "2027-02-15");
        assert_eq!(d(Frequency::BiWeekly, 2), "2027-01-29");
        assert_eq!(d(Frequency::Weekly, 1), "2027-01-08");
    }

    #[test]
    fn scheduled_periods_scale_with_frequency() {
        let mut i = LoanInput { term: 30, ..LoanInput::default() };
        assert_eq!(i.scheduled_periods(), 360);
        i.frequency = Frequency::BiWeekly;
        assert_eq!(i.scheduled_periods(), 780);
        i.term_unit = TermUnit::Months;
        i.term = 18;
        i.frequency = Frequency::Weekly;
        assert_eq!(i.scheduled_periods(), 78);
    }
}
