//! Amortization: builds the period-by-period schedule and the summary metrics.

use super::{Issue, LoanInput, scheduled_payment, solve_apr, validate};
use crate::Money;
use chrono::{Datelike, NaiveDate};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct ScheduleRow {
    pub period: u32,
    pub date: NaiveDate,
    pub beginning_balance: Money,
    /// Principal + interest + extra actually paid to the lender this period.
    pub payment: Money,
    /// Scheduled principal (excluding extra).
    pub principal: Money,
    pub interest: Money,
    pub extra: Money,
    /// Property tax + insurance + HOA.
    pub escrow: Money,
    pub pmi: Money,
    /// Everything leaving the borrower's account this period.
    pub total_outflow: Money,
    pub ending_balance: Money,
    pub cumulative_principal: Money,
    pub cumulative_interest: Money,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoanSummary {
    pub principal: Money,
    /// Scheduled principal & interest per period (M).
    pub payment: Money,
    pub escrow_per_period: Money,
    /// PMI in the first period (may stop later).
    pub pmi_per_period: Money,
    /// M + escrow + PMI for the first period.
    pub total_per_period: Money,
    /// `total_per_period` converted to a monthly figure, for budgeting across frequencies.
    pub monthly_equivalent_outflow: Money,
    pub num_payments: u32,
    pub scheduled_payments: u32,
    pub total_interest: Money,
    pub total_extra: Money,
    pub total_escrow: Money,
    pub total_pmi: Money,
    pub upfront_fees: Money,
    /// Principal + total interest + upfront fees.
    pub total_cost: Money,
    /// Total cost + all escrow and PMI: every dollar paid over the life of the loan.
    pub total_outflow: Money,
    pub first_payment_date: NaiveDate,
    pub payoff_date: NaiveDate,
    /// APR including points and lender fees (percent). `None` if it cannot be solved.
    pub apr_pct: Option<f64>,
    /// Last period PMI is charged, if it stops before payoff.
    pub pmi_last_period: Option<(u32, NaiveDate)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Savings {
    pub interest_saved: Money,
    pub payments_saved: u32,
    pub baseline_payoff_date: NaiveDate,
    pub baseline_total_interest: Money,
}

impl Savings {
    /// Approximate time saved, in whole months.
    pub fn months_saved(&self, payoff: NaiveDate) -> i32 {
        let b = self.baseline_payoff_date;
        (b.year() - payoff.year()) * 12 + b.month() as i32 - payoff.month() as i32
    }
}

#[derive(Debug, Clone)]
pub struct LoanResult {
    pub summary: LoanSummary,
    pub schedule: Vec<ScheduleRow>,
    /// The same loan without extra payments; present only when extras are entered.
    pub baseline_schedule: Option<Vec<ScheduleRow>>,
    pub savings: Option<Savings>,
    pub warnings: Vec<Issue>,
}

/// Validates the inputs and computes everything about one scenario.
pub fn calculate(input: &LoanInput) -> Result<LoanResult, Vec<Issue>> {
    let validation = validate(input);
    if !validation.is_ok() {
        return Err(validation.errors);
    }
    let mut warnings = validation.warnings;

    let payment = scheduled_payment(input);
    let schedule = amortize(input, payment, true);
    let baseline_schedule = input.has_extra_payments().then(|| amortize(input, payment, false));

    // APR is defined on the contractual payment stream (no voluntary prepayments).
    let contractual = baseline_schedule.as_ref().unwrap_or(&schedule);
    let apr_pct = if input.finance_charges() == Money::ZERO {
        Some(input.annual_rate_pct)
    } else {
        let flows: Vec<f64> = contractual.iter().map(|r| r.payment.dollars()).collect();
        let financed = (input.principal_money() - input.finance_charges()).dollars();
        solve_apr(financed, &flows, input.frequency.periods_per_year())
    };

    let summary = summarize(input, &schedule, payment, apr_pct);

    let savings = baseline_schedule.as_ref().map(|base| {
        let baseline_total_interest: Money = base.iter().map(|r| r.interest).sum();
        Savings {
            interest_saved: baseline_total_interest - summary.total_interest,
            payments_saved: (base.len() - schedule.len()) as u32,
            baseline_payoff_date: base.last().map(|r| r.date).unwrap_or(summary.payoff_date),
            baseline_total_interest,
        }
    });

    let last = summary.num_payments;
    for (i, lump) in input.lump_sums.iter().enumerate() {
        if lump.amount > 0.0 && lump.period > last && lump.period <= input.scheduled_periods() {
            warnings.push(Issue::new(
                "lump_sums",
                format!("Lump sum #{} (payment #{}) comes after the loan is already paid off (#{last}).", i + 1, lump.period),
            ));
        }
    }

    Ok(LoanResult { summary, schedule, baseline_schedule, savings, warnings })
}

/// Runs the amortization loop. Rounding is to the cent each period; the final
/// payment absorbs any residual so the balance ends at exactly zero.
pub fn amortize(input: &LoanInput, payment: Money, with_extras: bool) -> Vec<ScheduleRow> {
    let r = input.periodic_rate();
    let max_periods = input.scheduled_periods();
    let first_date = input.first_payment_date();
    let escrow = input.escrow_per_period();
    let pmi_amount = input.pmi_per_period();
    let property_value = input.property_value();
    let pmi_stop_balance = (input.costs.pmi_auto_cancel && property_value > 0.0)
        .then(|| Money::from_dollars(property_value * 0.78));

    let extra_each = if with_extras { Money::from_dollars(input.extra_per_period) } else { Money::ZERO };
    let mut lumps: HashMap<u32, Money> = HashMap::new();
    if with_extras {
        for l in &input.lump_sums {
            *lumps.entry(l.period).or_default() += Money::from_dollars(l.amount);
        }
    }

    let mut balance = input.principal_money();
    let mut cumulative_principal = Money::ZERO;
    let mut cumulative_interest = Money::ZERO;
    let mut rows = Vec::with_capacity(max_periods as usize);

    for period in 1..=max_periods {
        if !balance.is_positive() {
            break;
        }
        let beginning_balance = balance;
        let interest = balance.mul_rate(r);

        // Scheduled principal, capped at the balance; the final period sweeps residual cents.
        let mut principal = (payment - interest).max(Money::ZERO);
        if principal > balance || period == max_periods {
            principal = balance;
        }
        // Principal Paid = min(Remaining Balance, M − Interest + Extra)
        let extra_due = extra_each + lumps.get(&period).copied().unwrap_or_default();
        let extra = extra_due.min(balance - principal);

        let pmi = match pmi_stop_balance {
            _ if pmi_amount == Money::ZERO => Money::ZERO,
            Some(stop) if beginning_balance <= stop => Money::ZERO,
            _ => pmi_amount,
        };

        balance -= principal + extra;
        cumulative_principal += principal + extra;
        cumulative_interest += interest;
        let paid = principal + interest + extra;

        rows.push(ScheduleRow {
            period,
            date: input.frequency.payment_date(first_date, period - 1),
            beginning_balance,
            payment: paid,
            principal,
            interest,
            extra,
            escrow,
            pmi,
            total_outflow: paid + escrow + pmi,
            ending_balance: balance,
            cumulative_principal,
            cumulative_interest,
        });
    }
    rows
}

fn summarize(input: &LoanInput, rows: &[ScheduleRow], payment: Money, apr_pct: Option<f64>) -> LoanSummary {
    let principal = input.principal_money();
    let total_interest: Money = rows.iter().map(|r| r.interest).sum();
    let total_extra: Money = rows.iter().map(|r| r.extra).sum();
    let total_escrow: Money = rows.iter().map(|r| r.escrow).sum();
    let total_pmi: Money = rows.iter().map(|r| r.pmi).sum();
    let upfront_fees = input.upfront_total();
    let total_cost = principal + total_interest + upfront_fees;

    let first = rows.first();
    let escrow_per_period = input.escrow_per_period();
    let pmi_per_period = first.map(|r| r.pmi).unwrap_or_default();
    let total_per_period = payment + escrow_per_period + pmi_per_period;
    let ppy = f64::from(input.frequency.periods_per_year());

    let pmi_last_period = rows
        .iter()
        .rposition(|r| r.pmi.is_positive())
        .filter(|&i| i + 1 < rows.len())
        .map(|i| (rows[i].period, rows[i].date));

    LoanSummary {
        principal,
        payment,
        escrow_per_period,
        pmi_per_period,
        total_per_period,
        monthly_equivalent_outflow: total_per_period.mul_rate(ppy / 12.0),
        num_payments: rows.len() as u32,
        scheduled_payments: input.scheduled_periods(),
        total_interest,
        total_extra,
        total_escrow,
        total_pmi,
        upfront_fees,
        total_cost,
        total_outflow: total_cost + total_escrow + total_pmi,
        first_payment_date: input.first_payment_date(),
        payoff_date: rows.last().map(|r| r.date).unwrap_or_else(|| input.first_payment_date()),
        apr_pct,
        pmi_last_period,
    }
}

/// Calendar-year roll-up of a schedule (handy for tax-deductible interest).
#[derive(Debug, Clone, PartialEq)]
pub struct YearSummary {
    pub year: i32,
    pub payments: u32,
    pub principal: Money,
    pub interest: Money,
    pub extra: Money,
    pub escrow: Money,
    pub pmi: Money,
    pub total_outflow: Money,
    pub ending_balance: Money,
}

pub fn annual_summary(rows: &[ScheduleRow]) -> Vec<YearSummary> {
    let mut out: Vec<YearSummary> = Vec::new();
    for r in rows {
        let year = r.date.year();
        if out.last().is_none_or(|y| y.year != year) {
            out.push(YearSummary {
                year,
                payments: 0,
                principal: Money::ZERO,
                interest: Money::ZERO,
                extra: Money::ZERO,
                escrow: Money::ZERO,
                pmi: Money::ZERO,
                total_outflow: Money::ZERO,
                ending_balance: Money::ZERO,
            });
        }
        let y = out.last_mut().expect("pushed above");
        y.payments += 1;
        y.principal += r.principal;
        y.interest += r.interest;
        y.extra += r.extra;
        y.escrow += r.escrow;
        y.pmi += r.pmi;
        y.total_outflow += r.total_outflow;
        y.ending_balance = r.ending_balance;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Frequency, LumpSum, TermUnit};

    fn loan(amount: f64, rate: f64, years: u32) -> LoanInput {
        LoanInput {
            loan_amount: amount,
            annual_rate_pct: rate,
            term: years,
            start_year: 2027,
            start_month: 1,
            ..LoanInput::default()
        }
    }

    fn assert_reconciles(input: &LoanInput, res: &LoanResult) {
        let rows = &res.schedule;
        assert_eq!(rows.last().unwrap().ending_balance, Money::ZERO, "balance must end at zero");
        let principal_paid: Money = rows.iter().map(|r| r.principal + r.extra).sum();
        assert_eq!(principal_paid, input.principal_money(), "principal must reconcile to the cent");
        for w in rows.windows(2) {
            assert_eq!(w[0].ending_balance, w[1].beginning_balance);
        }
        assert!(rows.iter().all(|r| r.ending_balance >= Money::ZERO));
    }

    #[test]
    fn standard_30_year_mortgage() {
        let i = loan(200_000.0, 6.5, 30);
        let res = calculate(&i).unwrap();
        assert_eq!(res.summary.payment.cents(), 126_414);
        assert_eq!(res.summary.num_payments, 360);
        assert_reconciles(&i, &res);
        // Final payment absorbs the accumulated sub-cent rounding of M (here about −$4.58).
        let last = res.schedule.last().unwrap().payment;
        assert!((last.cents() - 126_414).abs() < 1_000, "{last}");
        // Total interest ≈ $255,089 (360 × 1264.14 − 200,000).
        let ti = res.summary.total_interest.dollars();
        assert!((ti - 255_090.0).abs() < 10.0, "{ti}");
        assert_eq!(res.summary.payoff_date.to_string(), "2056-12-01");
        assert_eq!(res.summary.apr_pct, Some(6.5));
        assert!(res.savings.is_none());
    }

    #[test]
    fn zero_interest_loan() {
        let mut i = loan(10_000.0, 0.0, 0);
        i.term = 36;
        i.term_unit = TermUnit::Months;
        let res = calculate(&i).unwrap();
        assert_eq!(res.summary.payment.cents(), 27_778); // 10,000 / 36 = 277.777…
        assert_eq!(res.summary.total_interest, Money::ZERO);
        assert_reconciles(&i, &res);
        // Rounding up each month means the last payment is smaller.
        assert!(res.schedule.last().unwrap().payment.cents() < 27_778);
    }

    #[test]
    fn extra_payments_shorten_loan_and_save_interest() {
        let mut i = loan(200_000.0, 6.5, 30);
        i.extra_per_period = 200.0;
        i.lump_sums.push(LumpSum { period: 12, amount: 10_000.0 });
        let res = calculate(&i).unwrap();
        assert_reconciles(&i, &res);
        let s = res.savings.as_ref().unwrap();
        assert!(s.payments_saved > 100, "{}", s.payments_saved);
        assert!(s.interest_saved.dollars() > 100_000.0);
        assert_eq!(res.schedule[11].extra.cents(), 1_020_000);
        assert_eq!(
            res.summary.total_interest + s.interest_saved,
            s.baseline_total_interest
        );
    }

    #[test]
    fn huge_lump_sum_is_capped_at_balance() {
        let mut i = loan(10_000.0, 5.0, 5);
        i.lump_sums.push(LumpSum { period: 3, amount: 1_000_000.0 });
        let res = calculate(&i).unwrap();
        assert_eq!(res.summary.num_payments, 3);
        assert_reconciles(&i, &res);
    }

    #[test]
    fn accelerated_biweekly_pays_off_early() {
        let mut i = loan(300_000.0, 6.5, 30);
        i.frequency = Frequency::AcceleratedBiWeekly;
        let res = calculate(&i).unwrap();
        assert_reconciles(&i, &res);
        let years = f64::from(res.summary.num_payments) / 26.0;
        assert!(years > 23.0 && years < 26.0, "{years}");
    }

    #[test]
    fn plain_biweekly_keeps_the_term() {
        let mut i = loan(300_000.0, 6.5, 30);
        i.frequency = Frequency::BiWeekly;
        let res = calculate(&i).unwrap();
        assert_eq!(res.summary.num_payments, 780);
        assert_reconciles(&i, &res);
    }

    #[test]
    fn piti_and_pmi_auto_cancel() {
        let mut i = loan(360_000.0, 6.5, 30);
        i.include_recurring_costs = true;
        i.costs = crate::engine::RecurringCosts {
            property_tax_monthly: 400.0,
            insurance_monthly: 150.0,
            hoa_monthly: 50.0,
            pmi_monthly: 180.0,
            property_value: 400_000.0,
            pmi_auto_cancel: true,
        };
        let res = calculate(&i).unwrap();
        let s = &res.summary;
        assert_eq!(s.escrow_per_period.cents(), 60_000);
        assert_eq!(s.total_per_period, s.payment + Money::from_cents(60_000 + 18_000));
        let (last_pmi, _) = s.pmi_last_period.expect("PMI should stop");
        // Balance crosses 78% × 400k = 312k after a number of years.
        let row = &res.schedule[last_pmi as usize];
        assert!(row.beginning_balance.dollars() <= 312_000.0 && row.pmi == Money::ZERO);
        assert!(res.schedule[last_pmi as usize - 1].beginning_balance.dollars() > 312_000.0);
        assert_eq!(s.total_pmi, Money::from_cents(18_000 * i64::from(last_pmi)));
        assert_eq!(s.total_outflow, s.total_cost + s.total_escrow + s.total_pmi);
    }

    #[test]
    fn fees_raise_apr_and_total_cost() {
        let mut i = loan(200_000.0, 6.5, 30);
        i.fees.points_pct = 1.0;
        i.fees.lender_fees = 1_500.0;
        i.fees.other_closing_costs = 2_000.0;
        let res = calculate(&i).unwrap();
        let apr = res.summary.apr_pct.unwrap();
        assert!(apr > 6.6 && apr < 6.75, "{apr}");
        assert_eq!(res.summary.upfront_fees.cents(), 550_000);
        assert_eq!(
            res.summary.total_cost,
            res.summary.principal + res.summary.total_interest + res.summary.upfront_fees
        );
    }

    #[test]
    fn invalid_input_returns_errors_not_nan() {
        let i = loan(-1.0, 6.5, 30);
        assert!(calculate(&i).is_err());
    }

    #[test]
    fn annual_summary_groups_by_calendar_year() {
        let mut i = loan(20_000.0, 6.0, 2);
        i.start_month = 7;
        let res = calculate(&i).unwrap();
        let years = annual_summary(&res.schedule);
        assert_eq!(years.iter().map(|y| y.payments).collect::<Vec<_>>(), vec![6, 12, 6]);
        let total: Money = years.iter().map(|y| y.interest).sum();
        assert_eq!(total, res.summary.total_interest);
        assert_eq!(years.last().unwrap().ending_balance, Money::ZERO);
    }
}
