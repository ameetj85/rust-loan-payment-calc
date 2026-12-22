//! Left-hand panel: scenario list and the inputs of the selected scenario.

use super::AppState;
use eframe::egui::{self, Color32, RichText, Ui};
use loan_payment_calc::Money;
use loan_payment_calc::engine::{Frequency, Issue, LoanInput, LumpSum, TermUnit, validate};
use std::ops::RangeInclusive;

const LABEL_WIDTH: f32 = 118.0;
const FIELD_WIDTH: f32 = 96.0;
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn show(ui: &mut Ui, state: &mut AppState) {
    scenario_list(ui, state);
    ui.separator();

    let issues = {
        let v = validate(&state.current().input);
        let mut all = v.errors;
        all.extend(v.warnings.into_iter().map(|w| Issue { field: w.field, message: format!("⚠ {}", w.message) }));
        all
    };

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let input = &mut state.current_mut().input;
        loan_section(ui, input, &issues);
        extra_section(ui, input, &issues);
        costs_section(ui, input, &issues);
        fees_section(ui, input, &issues);
        ui.add_space(8.0);
        if ui.button("↺ Reset this scenario to defaults").clicked() {
            *input = LoanInput::default();
        }
    });
}

fn scenario_list(ui: &mut Ui, state: &mut AppState) {
    ui.horizontal(|ui| {
        ui.heading("Scenarios");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(state.scenarios.len() > 1, egui::Button::new("🗑")).on_hover_text("Delete").clicked() {
                state.delete_current();
            }
            if ui.button("⧉").on_hover_text("Duplicate (handy for side-by-side comparison)").clicked() {
                state.duplicate_current();
            }
            if ui.button("＋").on_hover_text("New scenario").clicked() {
                state.add_scenario(None, LoanInput::default());
            }
        });
    });
    ui.horizontal_wrapped(|ui| {
        for i in 0..state.scenarios.len() {
            let label = state.scenarios[i].name.clone();
            if ui.selectable_label(state.selected == i, label).clicked() {
                state.selected = i;
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(egui::TextEdit::singleline(&mut state.current_mut().name).desired_width(f32::INFINITY));
    });
}

// --- Sections ---------------------------------------------------------------

fn loan_section(ui: &mut Ui, input: &mut LoanInput, issues: &[Issue]) {
    egui::CollapsingHeader::new(RichText::new("Loan").strong()).default_open(true).show(ui, |ui| {
        ui.checkbox(&mut input.use_asset_pricing, "Calculate from purchase price")
            .on_hover_text("Price + sales tax − down payment − trade-in = amount financed");

        if input.use_asset_pricing {
            let a = &mut input.asset;
            money(ui, "Purchase price", &mut a.price, Some(1_000.0..=3_000_000.0));
            let max_down = a.price.max(1.0);
            money(ui, "Down payment", &mut a.down_payment, Some(0.0..=max_down));
            if a.price > 0.0 {
                indent_note(ui, &format!("{:.1}% down", a.down_payment / a.price * 100.0));
            }
            money(ui, "Trade-in value", &mut a.trade_in, None);
            percent(ui, "Sales tax", &mut a.sales_tax_pct, 0.0..=15.0, 0.0..=100.0);
            show_issues(ui, issues, "asset.");
            indent_note(ui, &format!("Amount financed: {}", Money::from_dollars(input.principal())));
        } else {
            money(ui, "Loan amount", &mut input.loan_amount, Some(1_000.0..=2_000_000.0));
        }
        show_issues(ui, issues, "loan_amount");

        percent(ui, "Interest rate (APR)", &mut input.annual_rate_pct, 0.0..=20.0, 0.0..=100.0);
        show_issues(ui, issues, "annual_rate_pct");

        row(ui, "Term", |ui| {
            let (range, speed) = match input.term_unit {
                TermUnit::Years => (1..=50, 0.1),
                TermUnit::Months => (1..=600, 1.0),
            };
            ui.add_sized([56.0, 20.0], egui::DragValue::new(&mut input.term).range(range.clone()).speed(speed));
            let before = input.term_unit;
            ui.selectable_value(&mut input.term_unit, TermUnit::Years, "years");
            ui.selectable_value(&mut input.term_unit, TermUnit::Months, "months");
            // Keep the same duration when switching units.
            match (before, input.term_unit) {
                (TermUnit::Years, TermUnit::Months) => input.term *= 12,
                (TermUnit::Months, TermUnit::Years) => input.term = (input.term / 12).max(1),
                _ => {}
            }
        });
        let slider_max = if input.term_unit == TermUnit::Years { 40 } else { 480 };
        indent(ui, |ui| {
            ui.spacing_mut().slider_width = (ui.available_width() - 8.0).max(60.0);
            ui.add(egui::Slider::new(&mut input.term, 1..=slider_max).show_value(false).clamping(egui::SliderClamping::Edits));
        });
        show_issues(ui, issues, "term");

        row(ui, "Payment frequency", |ui| {
            egui::ComboBox::from_id_salt("frequency").selected_text(input.frequency.label()).width(190.0).show_ui(ui, |ui| {
                for f in Frequency::ALL {
                    ui.selectable_value(&mut input.frequency, f, f.label());
                }
            });
        });
        if input.frequency.accelerated_divisor().is_some() {
            indent_note(ui, "Pays part of the monthly payment each period: about one extra monthly payment a year.");
        }

        row(ui, "First payment", |ui| {
            let m = input.start_month.clamp(1, 12) as usize;
            egui::ComboBox::from_id_salt("start_month").selected_text(MONTHS[m - 1]).width(64.0).show_ui(ui, |ui| {
                for (i, name) in MONTHS.iter().enumerate() {
                    ui.selectable_value(&mut input.start_month, i as u32 + 1, *name);
                }
            });
            ui.add(egui::DragValue::new(&mut input.start_year).range(1900..=2200));
        });
        show_issues(ui, issues, "start");
    });
}

fn extra_section(ui: &mut Ui, input: &mut LoanInput, issues: &[Issue]) {
    let header = if input.has_extra_payments() { "Extra payments ●" } else { "Extra payments" };
    egui::CollapsingHeader::new(RichText::new(header).strong()).id_salt("extra").default_open(true).show(ui, |ui| {
        let per = format!("Extra / {}", input.frequency.period_noun());
        money(ui, &per, &mut input.extra_per_period, Some(0.0..=5_000.0));
        show_issues(ui, issues, "extra_per_period");

        ui.label("One-time lump sums:");
        let first = input.first_payment_date();
        let mut remove = None;
        for (i, lump) in input.lump_sums.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label("Payment #");
                ui.add(egui::DragValue::new(&mut lump.period).range(1..=3_000));
                ui.add(egui::DragValue::new(&mut lump.amount).prefix("$").speed(50.0).range(0.0..=f64::MAX).max_decimals(2));
                let date = input.frequency.payment_date(first, lump.period.saturating_sub(1));
                ui.weak(date.format("%b %Y").to_string());
                if ui.small_button("✖").on_hover_text("Remove").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            input.lump_sums.remove(i);
        }
        if ui.button("＋ Add lump sum").clicked() {
            let ppy = input.frequency.periods_per_year();
            input.lump_sums.push(LumpSum { period: ppy, amount: 5_000.0 });
        }
        show_issues(ui, issues, "lump_sums");
    });
}

fn costs_section(ui: &mut Ui, input: &mut LoanInput, issues: &[Issue]) {
    egui::CollapsingHeader::new(RichText::new("Taxes, insurance & PMI (PITI)").strong())
        .id_salt("costs")
        .default_open(input.include_recurring_costs)
        .show(ui, |ui| {
            ui.checkbox(&mut input.include_recurring_costs, "Include in monthly outflow");
            ui.add_enabled_ui(input.include_recurring_costs, |ui| {
                let c = &mut input.costs;
                money(ui, "Property tax /mo", &mut c.property_tax_monthly, None);
                money(ui, "Insurance /mo", &mut c.insurance_monthly, None);
                money(ui, "HOA dues /mo", &mut c.hoa_monthly, None);
                money(ui, "PMI /mo", &mut c.pmi_monthly, None);
                if input.use_asset_pricing {
                    indent_note(ui, "Property value = purchase price");
                } else {
                    money(ui, "Property value", &mut c.property_value, None);
                }
                indent(ui, |ui| {
                    ui.checkbox(&mut c.pmi_auto_cancel, "Drop PMI at 78% loan-to-value");
                });
                if let Some(ltv) = input.initial_ltv_pct() {
                    indent_note(ui, &format!("Starting loan-to-value: {ltv:.1}%"));
                }
                show_issues(ui, issues, "costs.");
            });
        });
}

fn fees_section(ui: &mut Ui, input: &mut LoanInput, issues: &[Issue]) {
    egui::CollapsingHeader::new(RichText::new("Upfront fees").strong()).id_salt("fees").default_open(false).show(ui, |ui| {
        let f = &mut input.fees;
        money(ui, "Lender fees", &mut f.lender_fees, None);
        percent(ui, "Points", &mut f.points_pct, 0.0..=4.0, 0.0..=10.0);
        money(ui, "Other closing costs", &mut f.other_closing_costs, None);
        indent_note(ui, "Lender fees and points count toward the APR. All three count toward the total cost.");
        show_issues(ui, issues, "fees.");
    });
}

// --- Widgets ----------------------------------------------------------------

fn row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(LABEL_WIDTH, 20.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(LABEL_WIDTH);
                ui.label(label);
            },
        );
        add(ui);
    });
}

fn indent(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.add_space(LABEL_WIDTH + ui.spacing().item_spacing.x);
        ui.vertical(add);
    });
}

fn indent_note(ui: &mut Ui, text: &str) {
    indent(ui, |ui| {
        ui.add(egui::Label::new(RichText::new(text).small().weak()).wrap());
    });
}

/// Currency field paired with an optional slider for scrubbing.
fn money(ui: &mut Ui, label: &str, value: &mut f64, slider: Option<RangeInclusive<f64>>) {
    row(ui, label, |ui| {
        let speed = (value.abs() / 400.0).clamp(1.0, 1_000.0);
        ui.add_sized(
            [FIELD_WIDTH, 20.0],
            egui::DragValue::new(value).prefix("$").speed(speed).range(0.0..=f64::MAX).max_decimals(2),
        );
        if let Some(range) = slider {
            ui.spacing_mut().slider_width = (ui.available_width() - 8.0).max(40.0);
            ui.add(
                egui::Slider::new(value, range)
                    .logarithmic(true)
                    .smallest_positive(100.0)
                    .show_value(false)
                    .clamping(egui::SliderClamping::Edits),
            );
        }
    });
}

/// Percentage field (slider covers a typical range, the field allows the full range).
fn percent(ui: &mut Ui, label: &str, value: &mut f64, slider: RangeInclusive<f64>, full: RangeInclusive<f64>) {
    row(ui, label, |ui| {
        ui.add_sized(
            [FIELD_WIDTH, 20.0],
            egui::DragValue::new(value).suffix(" %").speed(0.01).range(full).fixed_decimals(3),
        );
        ui.spacing_mut().slider_width = (ui.available_width() - 8.0).max(40.0);
        ui.add(egui::Slider::new(value, slider).step_by(0.125).show_value(false).clamping(egui::SliderClamping::Edits));
    });
}

fn show_issues(ui: &mut Ui, issues: &[Issue], field_prefix: &str) {
    for issue in issues.iter().filter(|i| i.field.starts_with(field_prefix)) {
        let warn = issue.message.starts_with('⚠');
        let color = if warn { Color32::from_rgb(0xd9, 0x8c, 0x1f) } else { ui.visuals().error_fg_color };
        indent(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(&issue.message).small().color(color)).wrap());
        });
    }
}
