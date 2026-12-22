//! Donut and line charts.

use eframe::egui::{self, Color32, Pos2, Sense, Ui, epaint::Mesh};
use egui_plot::{Corner, Legend, Line, LineStyle, Plot, PlotPoints};
use loan_payment_calc::Money;
use loan_payment_calc::engine::{LoanResult, ScheduleRow};
use std::f32::consts::{FRAC_PI_2, TAU};

pub const PRINCIPAL: Color32 = Color32::from_rgb(0x3b, 0x82, 0xf6);
pub const INTEREST: Color32 = Color32::from_rgb(0xf5, 0x9e, 0x0b);
pub const FEES: Color32 = Color32::from_rgb(0x8b, 0x5c, 0xf6);
pub const ESCROW: Color32 = Color32::from_rgb(0x10, 0xb9, 0x81);
pub const PMI: Color32 = Color32::from_rgb(0xef, 0x44, 0x44);

/// Distinct colours for scenarios in comparison charts.
pub const SERIES: [Color32; 6] = [
    Color32::from_rgb(0x3b, 0x82, 0xf6),
    Color32::from_rgb(0xf5, 0x9e, 0x0b),
    Color32::from_rgb(0x10, 0xb9, 0x81),
    Color32::from_rgb(0xec, 0x48, 0x99),
    Color32::from_rgb(0x8b, 0x5c, 0xf6),
    Color32::from_rgb(0x14, 0xb8, 0xa6),
];

pub struct Slice {
    pub label: &'static str,
    pub value: Money,
    pub color: Color32,
}

/// Donut chart with a legend that shows amounts and percentages.
pub fn donut(ui: &mut Ui, slices: &[Slice], center_label: &str) {
    let total: f64 = slices.iter().map(|s| s.value.dollars().max(0.0)).sum();
    ui.horizontal(|ui| {
        let size = 170.0;
        let (response, painter) = ui.allocate_painter(egui::vec2(size, size), Sense::hover());
        let center = response.rect.center();
        let outer = size / 2.0 - 4.0;
        let inner = outer * 0.62;

        let mut mesh = Mesh::default();
        let mut start = -FRAC_PI_2;
        let mut hovered: Option<usize> = None;
        let hover_pos = response.hover_pos();

        for (idx, s) in slices.iter().enumerate() {
            if total <= 0.0 {
                break;
            }
            let frac = (s.value.dollars().max(0.0) / total) as f32;
            if frac <= 0.0 {
                continue;
            }
            let sweep = frac * TAU;
            let steps = ((frac * 160.0).ceil() as usize).max(2);
            for k in 0..steps {
                let a0 = start + sweep * k as f32 / steps as f32;
                let a1 = start + sweep * (k + 1) as f32 / steps as f32;
                let base = mesh.vertices.len() as u32;
                for (a, r) in [(a0, outer), (a1, outer), (a1, inner), (a0, inner)] {
                    mesh.colored_vertex(polar(center, r, a), s.color);
                }
                mesh.add_triangle(base, base + 1, base + 2);
                mesh.add_triangle(base, base + 2, base + 3);
            }
            if let Some(p) = hover_pos {
                let d = p - center;
                let dist = d.length();
                let mut ang = d.y.atan2(d.x);
                while ang < start {
                    ang += TAU;
                }
                if dist >= inner && dist <= outer && ang <= start + sweep {
                    hovered = Some(idx);
                }
            }
            start += sweep;
        }
        if total <= 0.0 {
            painter.circle_stroke(center, (outer + inner) / 2.0, egui::Stroke::new(outer - inner, ui.visuals().faint_bg_color));
        }
        painter.add(egui::Shape::mesh(mesh));
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            center_label,
            egui::FontId::proportional(13.0),
            ui.visuals().text_color(),
        );
        if let Some(i) = hovered {
            let s = &slices[i];
            response.on_hover_text(format!("{}: {} ({:.1}%)", s.label, s.value, s.value.dollars() / total * 100.0));
        }

        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.add_space(24.0);
            egui::Grid::new("donut_legend").num_columns(3).spacing([12.0, 6.0]).show(ui, |ui| {
                for s in slices.iter().filter(|s| s.value.is_positive()) {
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), Sense::hover());
                        ui.painter().rect_filled(rect, 2.0, s.color);
                        ui.label(s.label);
                    });
                    ui.label(s.value.to_string());
                    ui.weak(format!("{:.1}%", s.value.dollars() / total * 100.0));
                    ui.end_row();
                }
            });
        });
    });
}

fn polar(c: Pos2, r: f32, a: f32) -> Pos2 {
    Pos2::new(c.x + r * a.cos(), c.y + r * a.sin())
}

fn series(rows: &[ScheduleRow], ppy: f64, value: impl Fn(&ScheduleRow) -> Money, start: Option<Money>) -> Vec<[f64; 2]> {
    let mut pts = Vec::with_capacity(rows.len() + 1);
    if let Some(s) = start {
        pts.push([0.0, s.dollars()]);
    }
    pts.extend(rows.iter().map(|r| [f64::from(r.period) / ppy, value(r).dollars()]));
    pts
}

fn money_axis_plot(id: &str, height: f32) -> Plot<'static> {
    Plot::new(id.to_string())
        .height(height)
        .legend(Legend::default().position(Corner::RightTop))
        .x_axis_label("Years")
        .y_axis_formatter(|mark, _| Money::compact(mark.value))
        .x_axis_formatter(|mark, _| format!("{}", mark.value))
        .y_axis_min_width(48.0)
        .include_y(0.0)
        .allow_scroll(false)
        .allow_zoom(false)
        .allow_drag(false)
}

/// Remaining balance, cumulative principal and cumulative interest, plus the
/// no-extra-payments balance as a dashed overlay when extras are entered.
pub fn balance_over_time(ui: &mut Ui, res: &LoanResult, ppy: u32, height: f32) {
    let ppy = f64::from(ppy);
    let p0 = Some(res.summary.principal);
    let zero = Some(Money::ZERO);
    let balance = series(&res.schedule, ppy, |r| r.ending_balance, p0);
    let cum_principal = series(&res.schedule, ppy, |r| r.cumulative_principal, zero);
    let cum_interest = series(&res.schedule, ppy, |r| r.cumulative_interest, zero);
    let baseline = res.baseline_schedule.as_ref().map(|b| series(b, ppy, |r| r.ending_balance, p0));

    money_axis_plot("balance_over_time", height).show(ui, |plot| {
        plot.line(Line::new("Remaining balance", PlotPoints::from(balance)).color(PRINCIPAL).width(2.0).fill(0.0).fill_alpha(0.12));
        if let Some(b) = baseline {
            plot.line(
                Line::new("Balance without extra payments", PlotPoints::from(b))
                    .color(Color32::GRAY)
                    .style(LineStyle::dashed_loose()),
            );
        }
        plot.line(Line::new("Principal paid", PlotPoints::from(cum_principal)).color(ESCROW).width(1.5));
        plot.line(Line::new("Interest paid", PlotPoints::from(cum_interest)).color(INTEREST).width(1.5));
    });
}

/// Overlays the remaining balance of several scenarios.
pub fn compare_balances(ui: &mut Ui, items: &[(String, &LoanResult, u32)], height: f32) {
    let lines: Vec<(String, Vec<[f64; 2]>)> = items
        .iter()
        .map(|(name, res, ppy)| {
            (name.clone(), series(&res.schedule, f64::from(*ppy), |r| r.ending_balance, Some(res.summary.principal)))
        })
        .collect();
    money_axis_plot("compare_balances", height).show(ui, |plot| {
        for (i, (name, pts)) in lines.into_iter().enumerate() {
            plot.line(Line::new(name, PlotPoints::from(pts)).color(SERIES[i % SERIES.len()]).width(2.0));
        }
    });
}
