//! Encode a scenario as a URL-style query string so it can be bookmarked,
//! pasted into chat, or passed on the command line:
//!
//! `amount=300000&rate=6.5&term=30&unit=y&freq=monthly&start=2027-01&extra=100&lump=12:5000`
//!
//! The desktop equivalent of the spec's "encode inputs into the URL" feature.
//! Missing keys fall back to defaults; unknown keys are rejected so typos are noticed.

use crate::engine::{Frequency, LoanInput, LumpSum, TermUnit};

pub fn to_query(input: &LoanInput) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut put = |k: &str, v: String| parts.push(format!("{k}={v}"));
    let num = |v: f64| format_number(v);

    if input.use_asset_pricing {
        let a = &input.asset;
        put("price", num(a.price));
        put("down", num(a.down_payment));
        if a.trade_in > 0.0 {
            put("trade", num(a.trade_in));
        }
        if a.sales_tax_pct > 0.0 {
            put("salestax", num(a.sales_tax_pct));
        }
    } else {
        put("amount", num(input.loan_amount));
    }
    put("rate", num(input.annual_rate_pct));
    put("term", input.term.to_string());
    put("unit", if input.term_unit == TermUnit::Years { "y" } else { "m" }.into());
    put("freq", input.frequency.key().into());
    put("start", format!("{:04}-{:02}", input.start_year, input.start_month));
    if input.extra_per_period > 0.0 {
        put("extra", num(input.extra_per_period));
    }
    if !input.lump_sums.is_empty() {
        let l: Vec<String> = input.lump_sums.iter().map(|l| format!("{}:{}", l.period, num(l.amount))).collect();
        put("lump", l.join(","));
    }
    if input.include_recurring_costs {
        let c = &input.costs;
        put("tax", num(c.property_tax_monthly));
        put("ins", num(c.insurance_monthly));
        put("hoa", num(c.hoa_monthly));
        put("pmi", num(c.pmi_monthly));
        if !input.use_asset_pricing && c.property_value > 0.0 {
            put("value", num(c.property_value));
        }
        if !c.pmi_auto_cancel {
            put("pmicancel", "0".into());
        }
    }
    let f = &input.fees;
    if f.lender_fees > 0.0 {
        put("fees", num(f.lender_fees));
    }
    if f.points_pct > 0.0 {
        put("points", num(f.points_pct));
    }
    if f.other_closing_costs > 0.0 {
        put("closing", num(f.other_closing_costs));
    }
    parts.join("&")
}

/// Parses a query string. Accepts a bare query, one starting with `?`, or a
/// full link (everything up to the first `?` is ignored).
pub fn from_query(text: &str) -> Result<LoanInput, String> {
    let text = text.trim();
    let query = text.split_once('?').map_or(text, |(_, q)| q);
    let mut input = LoanInput::default();
    let mut has_recurring = false;

    for pair in query.split('&').map(str::trim).filter(|p| !p.is_empty()) {
        let (key, value) = pair.split_once('=').ok_or_else(|| format!("'{pair}' is missing '='"))?;
        let value = value.trim();
        let number = || -> Result<f64, String> {
            value.replace(',', "").parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("{key}: '{value}' is not a number"))
        };
        let key = key.trim().to_ascii_lowercase();
        match key.as_str() {
            "amount" => input.loan_amount = number()?,
            "price" => {
                input.use_asset_pricing = true;
                input.asset.price = number()?;
            }
            "down" => input.asset.down_payment = number()?,
            "trade" => input.asset.trade_in = number()?,
            "salestax" => input.asset.sales_tax_pct = number()?,
            "rate" => input.annual_rate_pct = number()?,
            "term" => input.term = value.parse().map_err(|_| format!("term: '{value}' is not a whole number"))?,
            "unit" => {
                input.term_unit = match value.to_ascii_lowercase().as_str() {
                    "y" | "yr" | "years" => TermUnit::Years,
                    "m" | "mo" | "months" => TermUnit::Months,
                    _ => return Err(format!("unit: '{value}' must be y or m")),
                }
            }
            "freq" => {
                input.frequency = Frequency::from_key(value).ok_or_else(|| format!("freq: unknown frequency '{value}'"))?
            }
            "start" => {
                let (y, m) = value.split_once('-').ok_or_else(|| format!("start: '{value}' must be YYYY-MM"))?;
                input.start_year = y.parse().map_err(|_| format!("start: bad year '{y}'"))?;
                input.start_month = m.parse().map_err(|_| format!("start: bad month '{m}'"))?;
            }
            "extra" => input.extra_per_period = number()?,
            "lump" => {
                input.lump_sums.clear();
                for item in value.split(',').filter(|s| !s.is_empty()) {
                    let (p, a) = item.split_once(':').ok_or_else(|| format!("lump: '{item}' must be period:amount"))?;
                    input.lump_sums.push(LumpSum {
                        period: p.parse().map_err(|_| format!("lump: bad period '{p}'"))?,
                        amount: a.parse().map_err(|_| format!("lump: bad amount '{a}'"))?,
                    });
                }
            }
            "tax" | "ins" | "hoa" | "pmi" | "value" | "pmicancel" => {
                has_recurring = true;
                let c = &mut input.costs;
                match key.as_str() {
                    "tax" => c.property_tax_monthly = number()?,
                    "ins" => c.insurance_monthly = number()?,
                    "hoa" => c.hoa_monthly = number()?,
                    "pmi" => c.pmi_monthly = number()?,
                    "value" => c.property_value = number()?,
                    _ => c.pmi_auto_cancel = value != "0",
                }
            }
            "fees" => input.fees.lender_fees = number()?,
            "points" => input.fees.points_pct = number()?,
            "closing" => input.fees.other_closing_costs = number()?,
            other => return Err(format!("unknown parameter '{other}'")),
        }
    }
    input.include_recurring_costs = has_recurring;
    Ok(input)
}

/// Shortest round-trippable decimal (no trailing `.0`).
fn format_number(v: f64) -> String {
    let s = format!("{v}");
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_full_scenario() {
        let mut i = LoanInput { start_year: 2027, start_month: 3, extra_per_period: 150.0, ..LoanInput::default() };
        i.use_asset_pricing = true;
        i.asset.price = 450_000.0;
        i.asset.down_payment = 50_000.0;
        i.frequency = Frequency::AcceleratedBiWeekly;
        i.lump_sums = vec![LumpSum { period: 12, amount: 5_000.0 }, LumpSum { period: 60, amount: 2_500.5 }];
        i.include_recurring_costs = true;
        i.costs.property_tax_monthly = 375.0;
        i.costs.pmi_monthly = 120.0;
        i.costs.pmi_auto_cancel = false;
        i.fees.points_pct = 0.5;
        i.fees.other_closing_costs = 3_200.0;

        let q = to_query(&i);
        assert_eq!(from_query(&q).unwrap(), i, "{q}");
    }

    #[test]
    fn parses_spec_example_and_links() {
        let i = from_query("https://example.invalid/calc?amount=300000&rate=6.5&term=30").unwrap();
        assert_eq!(i.loan_amount, 300_000.0);
        assert_eq!(i.annual_rate_pct, 6.5);
        assert_eq!(i.term, 30);
        assert_eq!(to_query(&i).split('&').next(), Some("amount=300000"));
    }

    #[test]
    fn rejects_garbage() {
        assert!(from_query("amount=abc").is_err());
        assert!(from_query("ammount=5").is_err());
        assert!(from_query("freq=daily").is_err());
        assert!(from_query("rate=NaN").is_err());
    }
}
