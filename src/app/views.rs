//! Central-panel views.

use super::charts::{self, Slice};
use super::{AppState, Grouping, Outcome};
use eframe::egui::{self, Color32, RichText, Ui};
use chrono::Datelike;
use egui_extras::{Column, TableBuilder};
use loan_payment_calc::Money;
use loan_payment_calc::engine::{
    Issue, LoanInput, LoanResult, TermUnit, annual_summary, max_borrowing,
};
use std::rc::Rc;

const GOOD: Color32 = Color32::from_rgb(0x16, 0xa3, 0x4a);
const WARN: Color32 = Color32::from_rgb(0xd9, 0x8c, 0x1f);

fn errors_panel(ui: &mut Ui, errors: &[Issue]) {
    ui.add_space(12.0);
    ui.heading("Results unavailable");
    ui.label("Fix these inputs to see results:");
    for e in errors {
        ui.colored_label(ui.visuals().error_fg_color, format!("• {}", e.message));
    }
}

/// Metric cards laid out in a responsive grid. (egui's `horizontal_wrapped`
/// cannot wrap framed groups, so the number per row is computed up front.)
#[derive(Default)]
struct Cards(Vec<(String, RichText, Option<String>)>);

impl Cards {
    fn add(&mut self, title: &str, value: impl Into<RichText>, note: Option<String>) {
        self.0.push((title.to_string(), value.into(), note));
    }

    fn show(self, ui: &mut Ui) {
        const MIN_WIDTH: f32 = 190.0;
        const MARGIN: f32 = 10.0;
        let gap = ui.spacing().item_spacing.x;
        let avail = ui.available_width();
        let per_row = (((avail + gap) / (MIN_WIDTH + gap)).floor() as usize).clamp(1, self.0.len().max(1));
        let width = (avail - gap * (per_row as f32 - 1.0)) / per_row as f32;
        for chunk in self.0.chunks(per_row) {
            ui.horizontal_top(|ui| {
                for (title, value, note) in chunk {
                    egui::Frame::group(ui.style()).inner_margin(MARGIN).corner_radius(6.0).show(ui, |ui| {
                        ui.set_width(width - 2.0 * MARGIN - 2.0);
                        ui.set_min_height(58.0);
                        ui.vertical(|ui| {
                            ui.weak(title);
                            ui.label(value.clone().size(20.0).strong());
                            if let Some(n) = note {
                                ui.small(n);
                            }
                        });
                    });
                }
            });
        }
    }
}

fn duration(months: i32) -> String {
    let (y, m) = (months / 12, months % 12);
    match (y, m) {
        (0, m) => format!("{m} mo"),
        (y, 0) => format!("{y} yr"),
        (y, m) => format!("{y} yr {m} mo"),
    }
}

fn term_text(input: &LoanInput) -> String {
    match input.term_unit {
        TermUnit::Years => format!("{} yr", input.term),
        TermUnit::Months => format!("{} mo", input.term),
    }
}

// --- Summary ----------------------------------------------------------------

pub fn summary(ui: &mut Ui, state: &mut AppState, outcome: &Rc<Outcome>) {
    let res = match outcome.as_ref() {
        Ok(r) => r,
        Err(errors) => return errors_panel(ui, errors),
    };
    let input = state.current().input.clone();
    let s = &res.summary;
    let per = input.frequency.period_noun();
    let monthly = input.frequency.periods_per_year() == 12;

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        // Headline metric
        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                ui.weak("Principal & interest");
                ui.label(RichText::new(s.payment.to_string()).size(36.0).strong().color(charts::PRINCIPAL));
                ui.weak(format!("per {per}"));
            });
            if input.include_recurring_costs {
                ui.add_space(32.0);
                ui.vertical(|ui| {
                    ui.weak("Total outflow (PITI + HOA)");
                    ui.label(RichText::new(s.total_per_period.to_string()).size(36.0).strong());
                    let pmi = if s.pmi_per_period.is_positive() { format!(" + {} PMI", s.pmi_per_period) } else { String::new() };
                    ui.weak(format!("per {per}: {} P&I + {} tax/ins/HOA{pmi}", s.payment, s.escrow_per_period));
                });
            }
            if !monthly {
                ui.add_space(32.0);
                ui.vertical(|ui| {
                    ui.weak("Monthly equivalent");
                    ui.label(RichText::new(s.monthly_equivalent_outflow.to_string()).size(24.0));
                });
            }
        });
        ui.add_space(8.0);
        budget_check(ui, state, s.monthly_equivalent_outflow);
        ui.add_space(8.0);

        // Key metrics
        let mut c = Cards::default();
            c.add("Loan amount", s.principal.to_string(), None);
            c.add("Total interest", s.total_interest.to_string(), Some(format!(
                "{:.0}% of principal",
                s.total_interest.dollars() / s.principal.dollars() * 100.0
            )));
            c.add("Total cost of loan", s.total_cost.to_string(), Some("principal + interest + fees".into()));
            c.add(
                "Payoff date",
                s.payoff_date.format("%b %Y").to_string(),
                Some(format!("{} payments", s.num_payments)),
            );
            let apr = s.apr_pct.map_or("n/a".to_string(), |a| format!("{a:.3}%"));
            c.add("APR", apr, Some(format!("note rate {:.3}%", input.annual_rate_pct)));
            if s.upfront_fees.is_positive() {
                c.add("Upfront fees", s.upfront_fees.to_string(), None);
            }
            if input.include_recurring_costs {
                c.add("Lifetime outflow", s.total_outflow.to_string(), Some("incl. taxes, insurance, HOA, PMI".into()));
                if s.total_pmi.is_positive() {
                    let note = match s.pmi_last_period {
                        Some((n, d)) => format!("ends after payment #{n} ({})", d.format("%b %Y")),
                        None => "charged for the life of the loan".into(),
                    };
                    c.add("Total PMI", s.total_pmi.to_string(), Some(note));
                }
            }
        c.show(ui);

        // Savings from extra payments
        if let Some(sv) = &res.savings {
            ui.add_space(8.0);
            egui::Frame::group(ui.style()).fill(GOOD.gamma_multiply(0.12)).inner_margin(10.0).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("💰 Extra payments").strong());
                    ui.separator();
                    ui.label(RichText::new(format!("Interest saved: {}", sv.interest_saved)).strong().color(GOOD));
                    ui.separator();
                    ui.label(RichText::new(format!(
                        "Time saved: {} ({} fewer payments)",
                        duration(sv.months_saved(s.payoff_date)),
                        sv.payments_saved
                    ))
                    .strong()
                    .color(GOOD));
                    ui.separator();
                    ui.label(format!(
                        "Payoff {} instead of {}",
                        s.payoff_date.format("%b %Y"),
                        sv.baseline_payoff_date.format("%b %Y")
                    ));
                });
            });
        }

        for w in &res.warnings {
            ui.colored_label(WARN, format!("⚠ {}", w.message));
        }

        ui.add_space(12.0);
        ui.columns(2, |cols| {
            cols[0].heading("Where the money goes");
            let mut slices = vec![
                Slice { label: "Principal", value: s.principal, color: charts::PRINCIPAL },
                Slice { label: "Interest", value: s.total_interest, color: charts::INTEREST },
                Slice { label: "Fees", value: s.upfront_fees, color: charts::FEES },
            ];
            if input.include_recurring_costs {
                slices.push(Slice { label: "Tax/ins/HOA", value: s.total_escrow, color: charts::ESCROW });
                slices.push(Slice { label: "PMI", value: s.total_pmi, color: charts::PMI });
            }
            let total = if input.include_recurring_costs { s.total_outflow } else { s.total_cost };
            charts::donut(&mut cols[0], &slices, &total.whole());

            cols[1].heading("Balance over time");
            charts::balance_over_time(&mut cols[1], res, input.frequency.periods_per_year(), 230.0);
        });
    });
}

/// Use case 1: does the payment fit the budget?
fn budget_check(ui: &mut Ui, state: &mut AppState, monthly_outflow: Money) {
    let a = &mut state.affordability;
    egui::Frame::group(ui.style()).inner_margin(8.0).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label("Monthly budget");
            ui.add(egui::DragValue::new(&mut a.monthly_budget).prefix("$").speed(10.0).range(0.0..=f64::MAX));
            if a.monthly_budget > 0.0 {
                let diff = Money::from_dollars(a.monthly_budget) - monthly_outflow;
                if diff >= Money::ZERO {
                    ui.colored_label(GOOD, format!("✔ Fits, with {diff} a month to spare"));
                } else {
                    ui.colored_label(ui.visuals().error_fg_color, format!("✖ Over budget by {} a month", Money::ZERO - diff));
                }
            }
            ui.separator();
            ui.label("Gross income /mo");
            ui.add(egui::DragValue::new(&mut a.gross_monthly_income).prefix("$").speed(50.0).range(0.0..=f64::MAX));
            if let Some((front, back)) = a.dti_ratios(monthly_outflow.dollars()) {
                let color = |v: f64, limit: f64| if v <= limit { GOOD } else { WARN };
                ui.colored_label(color(front, a.front_end_dti_pct), format!("Front-end DTI {front:.1}%"));
                ui.colored_label(color(back, a.back_end_dti_pct), format!("Back-end DTI {back:.1}%"));
            }
        });
    });
}

// --- Schedule ---------------------------------------------------------------

/// Returns `Some(annual)` when the user clicks export.
pub fn schedule(ui: &mut Ui, state: &mut AppState, outcome: &Rc<Outcome>) -> Option<bool> {
    let res = match outcome.as_ref() {
        Ok(r) => r,
        Err(errors) => {
            errors_panel(ui, errors);
            return None;
        }
    };
    let mut export = None;
    let costs = state.current().input.include_recurring_costs;
    ui.horizontal(|ui| {
        ui.heading("Amortization schedule");
        ui.separator();
        ui.selectable_value(&mut state.grouping, Grouping::Payment, "By payment");
        ui.selectable_value(&mut state.grouping, Grouping::Year, "By year");
        ui.separator();
        if ui.button("⬇ Export CSV…").clicked() {
            export = Some(state.grouping == Grouping::Year);
        }
    });
    ui.add_space(4.0);

    let text_height = egui::TextStyle::Body.resolve(ui.style()).size + 6.0;
    let right = egui::Layout::right_to_left(egui::Align::Center);
    let money_col = || Column::auto().at_least(92.0);

    let grouping = state.grouping;
    egui::ScrollArea::horizontal().auto_shrink([false, false]).show(ui, |ui| match grouping {
        Grouping::Payment => {
            let mut headers = vec!["#", "Date", "Beginning", "Payment", "Principal", "Interest", "Extra"];
            if costs {
                headers.extend(["Tax/ins/HOA", "PMI", "Total outflow"]);
            }
            headers.push("Ending balance");
            let rows = &res.schedule;
            let mut table = TableBuilder::new(ui)
                .striped(true)
                .cell_layout(right)
                .column(Column::auto().at_least(40.0))
                .column(Column::auto().at_least(80.0));
            for _ in 2..headers.len() {
                table = table.column(money_col());
            }
            table
                .header(text_height + 4.0, |mut h| {
                    for t in &headers {
                        h.col(|ui| {
                            ui.strong(*t);
                        });
                    }
                })
                .body(|body| {
                    body.rows(text_height, rows.len(), |mut row| {
                        let r = &rows[row.index()];
                        let mut cell = |s: String| {
                            row.col(|ui| {
                                ui.label(s);
                            });
                        };
                        cell(r.period.to_string());
                        cell(r.date.format("%b %d %Y").to_string());
                        cell(r.beginning_balance.to_string());
                        cell(r.payment.to_string());
                        cell(r.principal.to_string());
                        cell(r.interest.to_string());
                        cell(if r.extra.is_positive() { r.extra.to_string() } else { "–".into() });
                        if costs {
                            cell(r.escrow.to_string());
                            cell(r.pmi.to_string());
                            cell(r.total_outflow.to_string());
                        }
                        cell(r.ending_balance.to_string());
                    });
                });
        }
        Grouping::Year => {
            let years = annual_summary(&res.schedule);
            let headers = ["Year", "Payments", "Principal", "Interest", "Extra", "Tax/ins/HOA + PMI", "Total outflow", "Ending balance"];
            let mut table = TableBuilder::new(ui).striped(true).cell_layout(right).column(Column::auto().at_least(50.0));
            for _ in 1..headers.len() {
                table = table.column(money_col());
            }
            table
                .header(text_height + 4.0, |mut h| {
                    for t in headers {
                        h.col(|ui| {
                            ui.strong(t);
                        });
                    }
                })
                .body(|body| {
                    body.rows(text_height, years.len(), |mut row| {
                        let y = &years[row.index()];
                        let mut cell = |s: String| {
                            row.col(|ui| {
                                ui.label(s);
                            });
                        };
                        cell(y.year.to_string());
                        cell(y.payments.to_string());
                        cell(y.principal.to_string());
                        cell(y.interest.to_string());
                        cell(y.extra.to_string());
                        cell((y.escrow + y.pmi).to_string());
                        cell(y.total_outflow.to_string());
                        cell(y.ending_balance.to_string());
                    });
                });
        }
    });
    export
}

// --- Compare ----------------------------------------------------------------

pub fn compare(ui: &mut Ui, state: &mut AppState, outcomes: &[Rc<Outcome>]) {
    ui.horizontal(|ui| {
        ui.heading("Side-by-side comparison");
        if ui.button("⧉ Duplicate selected scenario").clicked() {
            state.duplicate_current();
        }
    });
    if state.scenarios.len() < 2 {
        ui.label("Add or duplicate a scenario (for example a 15-year and a 30-year version of the same loan) to compare them here.");
    }
    ui.add_space(6.0);

    let ok: Vec<(usize, &LoanResult)> =
        outcomes.iter().enumerate().filter_map(|(i, o)| o.as_ref().as_ref().ok().map(|r| (i, r))).collect();

    // Rows: label, per-scenario value, numeric key for "best" highlighting (lower is better).
    type Metric<'a> = (&'a str, Box<dyn Fn(usize, &LoanResult) -> (String, Option<i64>) + 'a>);
    let inputs: Vec<LoanInput> = state.scenarios.iter().map(|s| s.input.clone()).collect();
    let inp = &inputs;
    let metrics: Vec<Metric> = vec![
        ("Loan amount", Box::new(|_, r| (r.summary.principal.to_string(), None))),
        ("Rate", Box::new(|i, _| (format!("{:.3}%", inp[i].annual_rate_pct), None))),
        ("Term", Box::new(|i, _| (term_text(&inp[i]), None))),
        ("Frequency", Box::new(|i, _| (inp[i].frequency.label().to_string(), None))),
        ("Payment (P&I)", Box::new(|i, r| (format!("{} / {}", r.summary.payment, inp[i].frequency.period_noun()), None))),
        ("Monthly outflow", Box::new(|_, r| {
            let m = r.summary.monthly_equivalent_outflow;
            (m.to_string(), Some(m.cents()))
        })),
        ("Total interest", Box::new(|_, r| (r.summary.total_interest.to_string(), Some(r.summary.total_interest.cents())))),
        ("Total cost", Box::new(|_, r| (r.summary.total_cost.to_string(), Some(r.summary.total_cost.cents())))),
        ("APR", Box::new(|_, r| match r.summary.apr_pct {
            Some(a) => (format!("{a:.3}%"), Some((a * 1e6) as i64)),
            None => ("n/a".into(), None),
        })),
        ("Payoff date", Box::new(|_, r| {
            let d = r.summary.payoff_date;
            (d.format("%b %Y").to_string(), Some(i64::from(d.num_days_from_ce())))
        })),
        ("Interest saved by extras", Box::new(|_, r| {
            (r.savings.as_ref().map_or("–".into(), |s| s.interest_saved.to_string()), None)
        })),
    ];

    egui::ScrollArea::both().auto_shrink([false, true]).max_height(ui.available_height() * 0.55).show(ui, |ui| {
        egui::Grid::new("compare_grid").striped(true).spacing([24.0, 6.0]).show(ui, |ui| {
            ui.label("");
            for (i, s) in state.scenarios.iter().enumerate() {
                let color = charts::SERIES[i % charts::SERIES.len()];
                let text = RichText::new(&s.name).strong().color(color);
                if ui.selectable_label(state.selected == i, text).clicked() {
                    state.selected = i;
                }
            }
            ui.end_row();

            for (label, f) in &metrics {
                ui.strong(*label);
                let vals: Vec<Option<(String, Option<i64>)>> = outcomes
                    .iter()
                    .enumerate()
                    .map(|(i, o)| o.as_ref().as_ref().ok().map(|r| f(i, r)))
                    .collect();
                let keys: Vec<i64> = vals.iter().flatten().filter_map(|v| v.1).collect();
                let best = (keys.len() > 1 && keys.iter().any(|k| *k != keys[0])).then(|| *keys.iter().min().unwrap());
                for v in vals {
                    match v {
                        Some((text, key)) if key.is_some() && key == best => {
                            ui.label(RichText::new(format!("{text} ★")).color(GOOD).strong());
                        }
                        Some((text, _)) => {
                            ui.label(text);
                        }
                        None => {
                            ui.colored_label(ui.visuals().error_fg_color, "invalid input");
                        }
                    }
                }
                ui.end_row();
            }
        });
    });
    ui.small("★ = lowest in that row");

    if !ok.is_empty() {
        ui.add_space(8.0);
        ui.heading("Remaining balance");
        let items: Vec<(String, &LoanResult, u32)> = ok
            .iter()
            .map(|(i, r)| (state.scenarios[*i].name.clone(), *r, inputs[*i].frequency.periods_per_year()))
            .collect();
        let h = ui.available_height().max(180.0);
        charts::compare_balances(ui, &items, h);
    }
}

// --- Affordability (reverse calculation) ------------------------------------

pub fn affordability(ui: &mut Ui, state: &mut AppState) {
    ui.heading("How much can I borrow?");
    let input = state.current().input.clone();
    ui.label(format!(
        "Uses the rate, term, frequency{} of “{}”: {:.3}%, {}, {}.",
        if input.include_recurring_costs { " and taxes/insurance/PMI" } else { "" },
        state.current().name,
        input.annual_rate_pct,
        term_text(&input),
        input.frequency.label().to_lowercase()
    ));
    ui.add_space(8.0);

    let a = &mut state.affordability;
    egui::Grid::new("afford_inputs").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        ui.label("Max monthly payment");
        ui.add(egui::DragValue::new(&mut a.monthly_budget).prefix("$").speed(10.0).range(0.0..=f64::MAX));
        ui.end_row();
        ui.label("Gross monthly income");
        ui.add(egui::DragValue::new(&mut a.gross_monthly_income).prefix("$").speed(50.0).range(0.0..=f64::MAX));
        ui.end_row();
        ui.label("Other monthly debts");
        ui.add(egui::DragValue::new(&mut a.other_monthly_debts).prefix("$").speed(10.0).range(0.0..=f64::MAX));
        ui.end_row();
        ui.label("DTI limits (front / back)");
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut a.front_end_dti_pct).suffix(" %").range(0.0..=100.0));
            ui.add(egui::DragValue::new(&mut a.back_end_dti_pct).suffix(" %").range(0.0..=100.0));
            ui.checkbox(&mut a.apply_dti_limit, "Cap budget at DTI limit");
        });
        ui.end_row();
    });
    ui.add_space(12.0);

    match max_borrowing(&input, a) {
        Err(errors) => {
            for e in errors {
                ui.colored_label(ui.visuals().error_fg_color, format!("• {}", e.message));
            }
        }
        Ok(r) => {
            let mut c = Cards::default();
                c.add("Maximum loan amount", RichText::new(r.max_principal.to_string()).color(charts::PRINCIPAL), None);
                if let Some(price) = r.max_asset_price {
                    c.add("Maximum purchase price", price.to_string(), Some(format!(
                        "with {} down, {} trade-in",
                        Money::from_dollars(input.asset.down_payment).whole(),
                        Money::from_dollars(input.asset.trade_in).whole()
                    )));
                }
                c.add("Monthly payment used", r.target_monthly.to_string(), Some(if r.limited_by_dti {
                    "capped by DTI limit".into()
                } else {
                    "your budget".into()
                }));
                if r.monthly_recurring_costs.is_positive() {
                    c.add("Taxes, insurance & PMI", r.monthly_recurring_costs.to_string(), Some("deducted first".into()));
                }
                c.add("Left for principal & interest", r.pi_budget_monthly.to_string(), None);
                if let Some(limit) = r.dti_limit {
                    c.add("DTI payment limit", limit.to_string(), None);
                }
            c.show(ui);

            ui.add_space(8.0);
            let target = if input.use_asset_pricing { "purchase price" } else { "loan amount" };
            if ui.button(format!("Use this as the scenario's {target}")).clicked() {
                let cur = &mut state.current_mut().input;
                match r.max_asset_price {
                    Some(price) => cur.asset.price = price.dollars(),
                    None => cur.loan_amount = r.max_principal.dollars(),
                }
            }

            // Rate sensitivity: how borrowing power moves with the rate.
            ui.add_space(12.0);
            ui.heading("Rate sensitivity");
            let a = state.affordability.clone();
            egui::Grid::new("rate_sensitivity").striped(true).spacing([24.0, 4.0]).show(ui, |ui| {
                ui.strong("Rate");
                ui.strong("Max loan");
                ui.strong("Change");
                ui.end_row();
                for step in -4..=4 {
                    let rate = input.annual_rate_pct + f64::from(step) * 0.5;
                    if rate < 0.0 {
                        continue;
                    }
                    let probe = LoanInput { annual_rate_pct: rate, ..input.clone() };
                    if let Ok(pr) = max_borrowing(&probe, &a) {
                        let text = format!("{rate:.2}%");
                        if step == 0 { ui.strong(text) } else { ui.label(text) };
                        ui.label(pr.max_principal.whole());
                        let d = pr.max_principal - r.max_principal;
                        ui.weak(if step == 0 { "–".into() } else { format!("{}{}", if d >= Money::ZERO { "+" } else { "" }, d.whole()) });
                        ui.end_row();
                    }
                }
            });
        }
    }
}
