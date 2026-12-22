//! Closed-form formulas and numeric solvers: level payment, reverse
//! ("how much can I borrow?"), APR and debt-to-income affordability.

use super::{Issue, LoanInput, validate};
use crate::Money;
use serde::{Deserialize, Serialize};

/// Standard amortizing payment: `M = P·r(1+r)^n / ((1+r)^n − 1)`, with the
/// `r = 0` fallback `M = P / n`.
pub fn level_payment(principal: f64, periodic_rate: f64, periods: u32) -> f64 {
    let n = f64::from(periods.max(1));
    if periodic_rate == 0.0 {
        return principal / n;
    }
    let growth = (1.0 + periodic_rate).powf(n);
    principal * periodic_rate * growth / (growth - 1.0)
}

/// Inverse of [`level_payment`]: the principal a given payment can support.
pub fn principal_for_payment(payment: f64, periodic_rate: f64, periods: u32) -> f64 {
    let n = f64::from(periods.max(1));
    if periodic_rate == 0.0 {
        return payment * n;
    }
    payment * (1.0 - (1.0 + periodic_rate).powf(-n)) / periodic_rate
}

/// The scheduled principal & interest payment for a scenario, rounded to the cent.
pub fn scheduled_payment(input: &LoanInput) -> Money {
    let p = input.principal();
    let m = match input.frequency.accelerated_divisor() {
        Some(div) => {
            level_payment(p, input.annual_rate_pct / 100.0 / 12.0, input.term_months()) / f64::from(div)
        }
        None => level_payment(p, input.periodic_rate(), input.scheduled_periods()),
    };
    Money::from_dollars(m)
}

/// Annual Percentage Rate: the rate at which the present value of the actual
/// payment stream equals the amount financed (principal − prepaid finance charges).
/// Returns a percentage. Solved by bisection (PV is monotonic in the rate).
pub fn solve_apr(amount_financed: f64, payments: &[f64], periods_per_year: u32) -> Option<f64> {
    if amount_financed <= 0.0 || payments.is_empty() {
        return None;
    }
    let pv = |r: f64| -> f64 {
        let mut discount = 1.0;
        let mut total = 0.0;
        for p in payments {
            discount /= 1.0 + r;
            total += p * discount;
        }
        total
    };
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    if pv(lo) < amount_financed || pv(hi) > amount_financed {
        return None;
    }
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if pv(mid) > amount_financed { lo = mid } else { hi = mid }
        if hi - lo < 1e-12 {
            break;
        }
    }
    Some(0.5 * (lo + hi) * f64::from(periods_per_year) * 100.0)
}

/// Inputs for the reverse calculation (use case 4) and the budget check (use case 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AffordabilityInput {
    /// Maximum total monthly outflow the borrower is comfortable with
    /// (principal + interest + any taxes/insurance/HOA/PMI). 0 = not set.
    pub monthly_budget: f64,
    /// Gross monthly income, for debt-to-income limits. 0 = not set.
    pub gross_monthly_income: f64,
    /// Other monthly debt payments (cars, student loans, card minimums).
    pub other_monthly_debts: f64,
    pub front_end_dti_pct: f64,
    pub back_end_dti_pct: f64,
    /// Cap the budget at what DTI guidelines allow.
    pub apply_dti_limit: bool,
}

impl Default for AffordabilityInput {
    fn default() -> Self {
        AffordabilityInput {
            monthly_budget: 2_500.0,
            gross_monthly_income: 0.0,
            other_monthly_debts: 0.0,
            front_end_dti_pct: 28.0,
            back_end_dti_pct: 36.0,
            apply_dti_limit: false,
        }
    }
}

impl AffordabilityInput {
    /// Maximum monthly housing/loan payment allowed by the 28/36-style DTI rule.
    pub fn dti_limit(&self) -> Option<f64> {
        (self.gross_monthly_income > 0.0).then(|| {
            let front = self.gross_monthly_income * self.front_end_dti_pct / 100.0;
            let back = self.gross_monthly_income * self.back_end_dti_pct / 100.0 - self.other_monthly_debts;
            front.min(back).max(0.0)
        })
    }

    /// (front-end %, back-end %) DTI for a given monthly loan outflow.
    pub fn dti_ratios(&self, monthly_outflow: f64) -> Option<(f64, f64)> {
        (self.gross_monthly_income > 0.0).then(|| {
            let inc = self.gross_monthly_income;
            (monthly_outflow / inc * 100.0, (monthly_outflow + self.other_monthly_debts) / inc * 100.0)
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AffordabilityResult {
    /// Monthly outflow the solve targeted (budget, possibly capped by DTI).
    pub target_monthly: Money,
    pub dti_limit: Option<Money>,
    pub limited_by_dti: bool,
    /// Taxes, insurance, HOA and PMI that come out of the budget first.
    pub monthly_recurring_costs: Money,
    pub pi_budget_monthly: Money,
    pub max_principal: Money,
    /// When asset pricing is on: the price reachable with the current down payment & trade-in.
    pub max_asset_price: Option<Money>,
}

/// "How much can I borrow?": uses the scenario's rate, term, frequency and
/// recurring costs, and solves for the principal.
pub fn max_borrowing(loan: &LoanInput, a: &AffordabilityInput) -> Result<AffordabilityResult, Vec<Issue>> {
    let mut errors: Vec<Issue> = validate(loan)
        .errors
        .into_iter()
        // The principal itself is what we are solving for.
        .filter(|e| !e.field.starts_with("loan_amount") && !e.field.starts_with("asset.") && !e.field.starts_with("fees."))
        .collect();
    for (label, v) in [
        ("Monthly budget", a.monthly_budget),
        ("Income", a.gross_monthly_income),
        ("Other debts", a.other_monthly_debts),
        ("DTI limit", a.front_end_dti_pct),
        ("DTI limit", a.back_end_dti_pct),
    ] {
        if !v.is_finite() || v < 0.0 {
            errors.push(Issue::new("affordability", format!("{label} must be a non-negative number.")));
        }
    }
    let dti_limit = if a.apply_dti_limit { a.dti_limit() } else { None };
    if a.apply_dti_limit && dti_limit.is_none() {
        errors.push(Issue::new("affordability", "Enter gross monthly income to apply a DTI limit."));
    }
    if a.monthly_budget <= 0.0 && dti_limit.is_none() {
        errors.push(Issue::new("affordability", "Enter a monthly budget, or income with the DTI limit on."));
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    let budget = if a.monthly_budget > 0.0 { a.monthly_budget } else { f64::INFINITY };
    let target = match dti_limit {
        Some(limit) => budget.min(limit),
        None => budget,
    };
    let limited_by_dti = dti_limit.is_some_and(|l| l < budget);
    let costs = loan.monthly_recurring_costs();
    let pi_monthly = (target - costs).max(0.0);

    let principal = match loan.frequency.accelerated_divisor() {
        // Accelerated payments are derived from the monthly payment.
        Some(_) => principal_for_payment(pi_monthly, loan.annual_rate_pct / 100.0 / 12.0, loan.term_months()),
        None => {
            let per_period = pi_monthly * 12.0 / f64::from(loan.frequency.periods_per_year());
            principal_for_payment(per_period, loan.periodic_rate(), loan.scheduled_periods())
        }
    };
    // Round down: never report a principal whose payment exceeds the budget.
    let max_principal = Money::from_cents((principal * 100.0).floor() as i64);

    Ok(AffordabilityResult {
        target_monthly: Money::from_dollars(target),
        dti_limit: dti_limit.map(Money::from_dollars),
        limited_by_dti,
        monthly_recurring_costs: Money::from_dollars(costs),
        pi_budget_monthly: Money::from_dollars(pi_monthly),
        max_principal,
        max_asset_price: loan
            .use_asset_pricing
            .then(|| Money::from_dollars(loan.asset.price_for_principal(max_principal.dollars()))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Frequency;

    fn loan() -> LoanInput {
        LoanInput { start_year: 2027, start_month: 1, ..LoanInput::default() }
    }

    #[test]
    fn known_mortgage_payment() {
        // $200,000 at 6.5% for 30 years → $1,264.14/month (published amortization tables).
        let m = level_payment(200_000.0, 0.065 / 12.0, 360);
        assert_eq!(Money::from_dollars(m).cents(), 126_414);
    }

    #[test]
    fn zero_rate_falls_back_to_straight_line() {
        assert_eq!(level_payment(12_000.0, 0.0, 12), 1_000.0);
        assert_eq!(principal_for_payment(1_000.0, 0.0, 12), 12_000.0);
    }

    #[test]
    fn reverse_is_inverse_of_forward() {
        let r = 0.07 / 12.0;
        let m = level_payment(275_000.0, r, 180);
        assert!((principal_for_payment(m, r, 180) - 275_000.0).abs() < 1e-6);
    }

    #[test]
    fn accelerated_biweekly_is_half_monthly() {
        let mut i = loan();
        let monthly = scheduled_payment(&i);
        i.frequency = Frequency::AcceleratedBiWeekly;
        let half = scheduled_payment(&i);
        assert!((half.cents() * 2 - monthly.cents()).abs() <= 1);
    }

    #[test]
    fn apr_equals_note_rate_without_fees_and_rises_with_fees() {
        let m = level_payment(200_000.0, 0.065 / 12.0, 360);
        let payments = vec![m; 360];
        let apr = solve_apr(200_000.0, &payments, 12).unwrap();
        assert!((apr - 6.5).abs() < 1e-6, "{apr}");
        let apr_fees = solve_apr(196_000.0, &payments, 12).unwrap();
        assert!(apr_fees > 6.6 && apr_fees < 6.8, "{apr_fees}");
    }

    #[test]
    fn max_borrowing_subtracts_recurring_costs() {
        let mut i = loan();
        let a = AffordabilityInput { monthly_budget: 1_264.14, ..Default::default() };
        let r = max_borrowing(&i, &a).unwrap();
        assert!((r.max_principal.dollars() - 200_000.0).abs() < 1.0, "{}", r.max_principal);

        i.include_recurring_costs = true;
        i.costs.property_tax_monthly = 264.14;
        let r = max_borrowing(&i, &AffordabilityInput { monthly_budget: 1_528.28, ..a.clone() }).unwrap();
        assert!((r.max_principal.dollars() - 200_000.0).abs() < 1.0);
        assert_eq!(r.monthly_recurring_costs.cents(), 26_414);
    }

    #[test]
    fn dti_limit_caps_budget() {
        let a = AffordabilityInput {
            monthly_budget: 5_000.0,
            gross_monthly_income: 10_000.0,
            other_monthly_debts: 1_000.0,
            apply_dti_limit: true,
            ..Default::default()
        };
        // front: 2,800; back: 3,600 − 1,000 = 2,600
        assert_eq!(a.dti_limit(), Some(2_600.0));
        let r = max_borrowing(&loan(), &a).unwrap();
        assert!(r.limited_by_dti);
        assert_eq!(r.target_monthly.cents(), 260_000);
    }
}
