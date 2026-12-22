mod app;

use eframe::egui;
use loan_payment_calc::engine::calculate;
use loan_payment_calc::{export, share};

const HELP: &str = "\
Loan Payment Calculator

USAGE:
    loan-payment-calc [SHARE_STRING]          open the app (optionally preloading a scenario)
    loan-payment-calc --summary SHARE_STRING  print a summary and exit
    loan-payment-calc --csv SHARE_STRING      print the amortization schedule as CSV and exit

SHARE_STRING example:
    \"amount=300000&rate=6.5&term=30&freq=monthly&extra=100&lump=12:5000\"
Keys: amount | price down trade salestax, rate, term, unit=y|m, freq, start=YYYY-MM,
      extra, lump=period:amount,..., tax ins hoa pmi value pmicancel=0, fees points closing";

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{HELP}");
            return Ok(());
        }
        Some(mode @ ("--summary" | "--csv")) => std::process::exit(headless(mode, args.get(1))),
        _ => {}
    }
    let preload = args.first().cloned();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Loan Payment Calculator")
            .with_inner_size([1320.0, 780.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Loan Payment Calculator",
        options,
        Box::new(move |cc| Ok(Box::new(app::LoanApp::new(cc, preload)))),
    )
}

fn headless(mode: &str, query: Option<&String>) -> i32 {
    let Some(query) = query else {
        eprintln!("{mode} needs a share string. See --help.");
        return 2;
    };
    let input = match share::from_query(query) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };
    let res = match calculate(&input) {
        Ok(r) => r,
        Err(errors) => {
            for e in errors {
                eprintln!("error: {}", e.message);
            }
            return 1;
        }
    };
    if mode == "--csv" {
        print!("{}", export::schedule_to_csv(&res.schedule));
        return 0;
    }
    let s = &res.summary;
    println!("Loan amount:        {}", s.principal);
    println!("Payment (P&I):      {} per {}", s.payment, input.frequency.period_noun());
    if input.include_recurring_costs {
        println!("Total per period:   {} (incl. {} escrow, {} PMI)", s.total_per_period, s.escrow_per_period, s.pmi_per_period);
    }
    println!("Monthly equivalent: {}", s.monthly_equivalent_outflow);
    println!("Total interest:     {}", s.total_interest);
    println!("Total cost:         {}", s.total_cost);
    if let Some(apr) = s.apr_pct {
        println!("APR:                {apr:.3}%");
    }
    println!("Payments:           {}", s.num_payments);
    println!("Payoff date:        {}", s.payoff_date.format("%b %Y"));
    if let Some(sv) = &res.savings {
        println!("Interest saved:     {}", sv.interest_saved);
        println!("Payments saved:     {}", sv.payments_saved);
    }
    for w in &res.warnings {
        println!("warning: {}", w.message);
    }
    0
}
