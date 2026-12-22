//! Input validation. Errors block calculation (they would produce NaN, ∞ or
//! nonsense); warnings are shown next to the results.

use super::LoanInput;

pub const MAX_PRINCIPAL: f64 = 1_000_000_000.0;
pub const MAX_RATE_PCT: f64 = 100.0;
pub const HIGH_RATE_WARN_PCT: f64 = 36.0;
pub const MAX_TERM_MONTHS: u32 = 600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    /// Machine-friendly field name, so a UI can place the message next to the input.
    pub field: &'static str,
    pub message: String,
}

impl Issue {
    pub fn new(field: &'static str, message: impl Into<String>) -> Self {
        Issue { field, message: message.into() }
    }
}

impl std::fmt::Display for Issue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

#[derive(Debug, Default, Clone)]
pub struct Validation {
    pub errors: Vec<Issue>,
    pub warnings: Vec<Issue>,
}

impl Validation {
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }

    fn error(&mut self, field: &'static str, msg: impl Into<String>) {
        self.errors.push(Issue::new(field, msg));
    }

    fn warn(&mut self, field: &'static str, msg: impl Into<String>) {
        self.warnings.push(Issue::new(field, msg));
    }

    /// Rejects NaN/∞ and negatives. Returns true if the value is usable.
    fn non_negative(&mut self, field: &'static str, label: &str, value: f64) -> bool {
        if !value.is_finite() {
            self.error(field, format!("{label} must be a number."));
            false
        } else if value < 0.0 {
            self.error(field, format!("{label} cannot be negative."));
            false
        } else {
            true
        }
    }
}

pub fn validate(input: &LoanInput) -> Validation {
    let mut v = Validation::default();

    // --- Principal ---------------------------------------------------------
    if input.use_asset_pricing {
        let a = &input.asset;
        v.non_negative("asset.price", "Price", a.price);
        v.non_negative("asset.down_payment", "Down payment", a.down_payment);
        v.non_negative("asset.trade_in", "Trade-in value", a.trade_in);
        if v.non_negative("asset.sales_tax_pct", "Sales tax", a.sales_tax_pct) && a.sales_tax_pct > 100.0 {
            v.error("asset.sales_tax_pct", "Sales tax cannot exceed 100%.");
        }
    } else {
        v.non_negative("loan_amount", "Loan amount", input.loan_amount);
    }
    if v.is_ok() {
        let p = input.principal();
        if p < 1.0 {
            let msg = if input.use_asset_pricing {
                "Down payment and trade-in cover the whole price: there is nothing to finance."
            } else {
                "Loan amount must be at least $1."
            };
            v.error("loan_amount", msg);
        } else if p > MAX_PRINCIPAL {
            v.error("loan_amount", "Loan amount cannot exceed $1,000,000,000.");
        }
    }

    // --- Rate --------------------------------------------------------------
    if v.non_negative("annual_rate_pct", "Interest rate", input.annual_rate_pct) {
        if input.annual_rate_pct > MAX_RATE_PCT {
            v.error("annual_rate_pct", "Interest rate cannot exceed 100%.");
        } else if input.annual_rate_pct > HIGH_RATE_WARN_PCT {
            v.warn(
                "annual_rate_pct",
                format!("{:.2}% is unusually high. Check that you entered an annual rate.", input.annual_rate_pct),
            );
        }
    }

    // --- Term & dates ------------------------------------------------------
    let months = input.term_months();
    if months == 0 {
        v.error("term", "Loan term must be at least 1 month.");
    } else if months > MAX_TERM_MONTHS {
        v.error("term", "Loan term cannot exceed 50 years.");
    }
    if !(1..=12).contains(&input.start_month) || !(1900..=2200).contains(&input.start_year) {
        v.error("start", "Start date is invalid.");
    }

    // --- Extra payments ----------------------------------------------------
    v.non_negative("extra_per_period", "Extra payment", input.extra_per_period);
    let n = input.scheduled_periods();
    for (i, lump) in input.lump_sums.iter().enumerate() {
        let label = format!("Lump sum #{}", i + 1);
        v.non_negative("lump_sums", &label, lump.amount);
        if lump.period == 0 {
            v.error("lump_sums", format!("{label}: payment number starts at 1."));
        } else if lump.period > n {
            v.warn("lump_sums", format!("{label} is after the last payment (#{n}) and will be ignored."));
        }
    }

    // --- Fees --------------------------------------------------------------
    let f = &input.fees;
    v.non_negative("fees.lender_fees", "Lender fees", f.lender_fees);
    v.non_negative("fees.other_closing_costs", "Closing costs", f.other_closing_costs);
    if v.non_negative("fees.points_pct", "Points", f.points_pct) && f.points_pct > 10.0 {
        v.error("fees.points_pct", "Points above 10% are not supported.");
    }
    if v.is_ok() && input.finance_charges().dollars() >= input.principal() {
        v.error("fees.lender_fees", "Fees and points cannot equal or exceed the loan amount.");
    }

    // --- Recurring costs ---------------------------------------------------
    if input.include_recurring_costs {
        let c = &input.costs;
        v.non_negative("costs.property_tax_monthly", "Property tax", c.property_tax_monthly);
        v.non_negative("costs.insurance_monthly", "Insurance", c.insurance_monthly);
        v.non_negative("costs.hoa_monthly", "HOA dues", c.hoa_monthly);
        v.non_negative("costs.pmi_monthly", "PMI", c.pmi_monthly);
        v.non_negative("costs.property_value", "Property value", c.property_value);

        if v.is_ok() {
            match input.initial_ltv_pct() {
                None if c.pmi_monthly > 0.0 && c.pmi_auto_cancel => v.warn(
                    "costs.property_value",
                    "Enter the property value so PMI can be cancelled at 78% loan-to-value. For now it is charged for the life of the loan.",
                ),
                Some(ltv) if ltv > 100.0 => {
                    v.warn("costs.property_value", format!("Loan-to-value is {ltv:.0}%: you would owe more than the property is worth."))
                }
                Some(ltv) if ltv > 80.0 && c.pmi_monthly == 0.0 => v.warn(
                    "costs.pmi_monthly",
                    format!("Loan-to-value is {ltv:.1}%. Conventional lenders usually require PMI above 80%."),
                ),
                _ => {}
            }
        }
    }

    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::TermUnit;

    fn base() -> LoanInput {
        LoanInput { start_year: 2027, start_month: 1, ..LoanInput::default() }
    }

    #[test]
    fn default_input_is_valid() {
        let v = validate(&base());
        assert!(v.is_ok(), "{:?}", v.errors);
        assert!(v.warnings.is_empty());
    }

    #[test]
    fn rejects_bad_numbers() {
        let cases: Vec<(&str, LoanInput)> = vec![
            ("loan_amount", LoanInput { loan_amount: -5.0, ..base() }),
            ("loan_amount", LoanInput { loan_amount: f64::NAN, ..base() }),
            ("loan_amount", LoanInput { loan_amount: 0.0, ..base() }),
            ("annual_rate_pct", LoanInput { annual_rate_pct: 150.0, ..base() }),
            ("annual_rate_pct", LoanInput { annual_rate_pct: f64::INFINITY, ..base() }),
            ("term", LoanInput { term: 0, ..base() }),
            ("term", LoanInput { term: 700, term_unit: TermUnit::Months, ..base() }),
            ("extra_per_period", LoanInput { extra_per_period: -1.0, ..base() }),
        ];
        for (field, input) in cases {
            let v = validate(&input);
            assert!(v.errors.iter().any(|e| e.field == field), "expected error on {field}: {:?}", v.errors);
        }
    }

    #[test]
    fn warns_on_high_rate_and_late_lump_sum() {
        let mut i = LoanInput { annual_rate_pct: 45.0, ..base() };
        i.lump_sums.push(crate::engine::LumpSum { period: 999, amount: 100.0 });
        let v = validate(&i);
        assert!(v.is_ok());
        assert_eq!(v.warnings.len(), 2);
    }

    #[test]
    fn rejects_fully_covered_purchase() {
        let mut i = LoanInput { use_asset_pricing: true, ..base() };
        i.asset.price = 20_000.0;
        i.asset.down_payment = 25_000.0;
        assert!(!validate(&i).is_ok());
    }
}
