//! CSV export. Money is written as plain decimals (`1234.56`) so spreadsheets
//! treat the columns as numbers.

use crate::engine::{ScheduleRow, YearSummary};

pub fn schedule_to_csv(rows: &[ScheduleRow]) -> String {
    let mut out = String::from(
        "Period,Date,Beginning Balance,Payment,Principal,Interest,Extra Payment,Escrow,PMI,Total Outflow,Ending Balance,Cumulative Interest\n",
    );
    for r in rows {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{}\n",
            r.period,
            r.date.format("%Y-%m-%d"),
            r.beginning_balance.plain(),
            r.payment.plain(),
            r.principal.plain(),
            r.interest.plain(),
            r.extra.plain(),
            r.escrow.plain(),
            r.pmi.plain(),
            r.total_outflow.plain(),
            r.ending_balance.plain(),
            r.cumulative_interest.plain(),
        ));
    }
    out
}

pub fn annual_to_csv(years: &[YearSummary]) -> String {
    let mut out = String::from("Year,Payments,Principal,Interest,Extra Payment,Escrow,PMI,Total Outflow,Ending Balance\n");
    for y in years {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{}\n",
            y.year,
            y.payments,
            y.principal.plain(),
            y.interest.plain(),
            y.extra.plain(),
            y.escrow.plain(),
            y.pmi.plain(),
            y.total_outflow.plain(),
            y.ending_balance.plain(),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{LoanInput, annual_summary, calculate};

    #[test]
    fn csv_has_header_and_one_line_per_period() {
        let i = LoanInput { loan_amount: 12_000.0, term: 1, start_year: 2027, start_month: 1, ..LoanInput::default() };
        let res = calculate(&i).unwrap();
        let csv = schedule_to_csv(&res.schedule);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 13);
        assert!(lines[1].starts_with("1,2027-01-01,12000.00,"));
        assert!(lines[12].ends_with(&format!(",0.00,{}", res.summary.total_interest.plain())));
        assert_eq!(annual_to_csv(&annual_summary(&res.schedule)).lines().count(), 2);
    }
}
