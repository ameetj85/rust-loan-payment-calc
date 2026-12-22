# Loan Payment Calculator

A native desktop loan calculator written in Rust with [egui](https://github.com/emilk/egui).
It is built from [functional-specs.md](functional-specs.md) and [use-cases.md](use-cases.md).

```sh
cargo run --release                                   # open the app
cargo run --release -- "amount=300000&rate=6.5&term=30"   # open with a scenario preloaded
cargo run --release -- --summary "amount=300000&rate=6.5&term=30&extra=100"
cargo run --release -- --csv "amount=300000&rate=6.5&term=30" > schedule.csv
cargo test                                            # engine unit tests
```

## Architecture

```
src/
├── lib.rs            library crate: the calculation engine (no UI dependencies)
├── money.rs          Money: exact i64 cents, formatting
├── engine/
│   ├── input.rs      LoanInput, Frequency, AssetPricing, RecurringCosts, UpfrontFees
│   ├── validate.rs   errors (block calculation) and warnings (shown with results)
│   ├── solve.rs      payment formula, reverse/affordability solver, APR solver
│   └── schedule.rs   amortization loop, summary, savings, yearly roll-up
├── share.rs          scenario ⇄ query string (amount=…&rate=…&term=…)
├── export.rs         CSV export
├── main.rs           binary: GUI launcher + headless --summary / --csv modes
└── app/              egui desktop UI
    ├── mod.rs        state, result cache, menus, persistence, file dialogs
    ├── inputs.rs     left panel: scenarios + inputs (slider + number field pairs)
    ├── views.rs      Summary, Schedule, Compare, "How much can I borrow?"
    └── charts.rs     donut chart, balance-over-time and comparison plots
```

**Design decisions**

- **The engine is a pure library.** `engine::calculate(&LoanInput) -> Result<LoanResult, Vec<Issue>>` does all the math, so the GUI and the CLI share one code path. Everything is unit-tested without a UI.
- **Money is stored in integer cents.** Interest is rounded to the cent each period, as a lender's ledger would. Principal always reconciles to the penny, and the final payment absorbs the residual so the balance ends at exactly $0.00. Floats are used only for rates and the closed-form formula.
- **Updates happen in real time without a Calculate button.** Results are cached per scenario and keyed by the exact input, so they are recomputed only when something changes.
- **Invalid input never produces NaN or ∞.** Validation runs before any math. Errors appear beside the field that caused them, and the results area lists what to fix.

## Spec coverage

| Spec item | Where |
|---|---|
| Standard formula; `r = 0` fallback `M = P/n` | `solve::level_payment` |
| Final-payment cap `min(balance, M − interest + extra)` | `schedule::amortize` |
| Validation: negatives, zero term, rate cap at 100%, warning above 36% | `validate.rs` |
| Number inputs paired with sliders; live updates | `app/inputs.rs` |
| Principal vs. interest donut | Summary view |
| Balance, cumulative principal and cumulative interest chart, with the no-extra-payments curve overlaid | Summary view |
| CSV export | File menu / Schedule view |
| Shareable URL-style parameters | Scenario → Copy share string / Load from share string, plus the command-line argument |
| Asset price − down payment − trade-in | "Calculate from purchase price" |
| Term in years/months; Monthly / Bi-weekly / Weekly | Loan section |
| Start date → calendar payoff date | "First payment" |
| Extra payment each period; one-time lump sums | Extra payments section |
| Tax / insurance / HOA / PMI (PITI) | Taxes, insurance & PMI section |
| Outputs: M, total outflow, total interest, total cost, payoff date, interest and time saved, amortization table | Summary + Schedule views |
| Use case 1: affordability check | Monthly budget bar on the Summary view |
| Use case 2: side-by-side comparison | Compare view, with the best value in each row starred and overlaid balance curves |
| Use case 3: payoff acceleration | Savings banner + dashed baseline curve |
| Use case 4: "How much can I borrow?" | Affordability view |
| Use case 5: true cost (PITI, fees) | Total outflow, lifetime outflow, APR |

## Features added beyond the spec

1. **APR including fees.** Lender fees and discount points are prepaid finance charges. The APR is solved numerically (bisection on present value) so it can be compared with the note rate. This is how US lenders quote APR under Truth in Lending.
2. **Automatic PMI cancellation.** PMI stops once the balance reaches 78% of the property value, the automatic termination point under the US Homeowners Protection Act. The app shows when PMI ends and the total PMI paid. It also warns when loan-to-value is above 80% and no PMI is entered.
3. **Accelerated bi-weekly and weekly payments.** These pay half or a quarter of the monthly payment each period, which works out to one extra monthly payment a year. Plain bi-weekly instead re-amortizes over the same term. The two are often confused, and the difference matters. Semi-monthly (24 payments a year) is also supported.
4. **Debt-to-income check.** Enter gross income and other debts to see front-end and back-end DTI against the 28/36 guideline. The DTI limit can optionally cap the "How much can I borrow?" result.
5. **Rate sensitivity table.** Shows maximum borrowing at ±2% around the current rate, in 0.5% steps.
6. **Multiple named scenarios.** Add, duplicate and delete scenarios, compare all of them, and save or load them as JSON.
7. **Yearly summary.** The schedule can be grouped by calendar year, which is useful for deductible mortgage interest. It can also be exported to CSV.
8. **Monthly equivalent.** Non-monthly frequencies also show a monthly figure, so the budget check and comparisons stay like-for-like.
9. **Upfront fees in total cost.** Fees and closing costs count toward the total cost of the loan.
10. **Persistence.** Scenarios and settings are restored on the next launch.
11. **Headless CLI.** `--summary` and `--csv` modes support scripting and quick checks.

## Assumptions and limitations

- Interest compounds once per payment period (`r = annual / periods per year`). Canadian semi-annual compounding is not modelled.
- Interest accrues per period, not per day. Day-count conventions (actual/365) are not modelled.
- The calculator is fixed-rate only; ARMs and rate changes are a natural next step. The schedule loop already reads the rate on every period.
- Escrow amounts are flat for the life of the loan. Tax and insurance inflation is not modelled.
- The APR excludes PMI. Regulation Z includes mortgage insurance in APR for some loan types.
