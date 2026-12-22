
## Core Use Cases

To ensure your calculator covers both basic estimates and real-world financial planning, design around these five primary use cases:
1. Quick Affordability Check: A user enters a target loan amount, term, and estimated interest rate to see if the resulting monthly payment fits their monthly budget.
2. Term & Rate Comparison (Side-by-Side): A user compares two or more scenarios—such as a 15-year vs. 30-year mortgage, or a 48-month vs. 72-month auto loan—to evaluate the trade-off between lower monthly payments and higher total lifetime interest.
3. Extra Payment & Payoff Acceleration: A user models adding a recurring extra monthly payment (e.g., +$100/month) or a one-time lump-sum payment to see how many months they can shave off the loan and how much interest they save.
4. Reverse Loan Calculation ("How much can I borrow?"): Instead of solving for the monthly payment, a user inputs the maximum monthly payment they can afford, along with the interest rate and term, to find their maximum borrowing limit.
5. True Cost of Borrowing (PITI / Escrow): For mortgages or asset-backed loans, a user factors in non-loan costs—such as property taxes, homeowners insurance, PMI, or origination fees—to see the actual cash outflow required every month.


## Functional Specification

### Required Inputs

• Loan Principal (P): Positive float/currency (e.g., $25,000). Note: If building for mortgages/autos, optionally include "Asset Price" minus "Down Payment" and "Trade-in Value" to auto-calculate P.
• Annual Interest Rate (\(r_{\text{annual}}\)): Percentage input (e.g., 6.5%), converted internally to a decimal (0.065).
• Loan Term (t): Integer input paired with a unit toggle (Years or Months).
• Payment Frequency: Dropdown (default: Monthly, with optional support for Bi-weekly or Weekly).

### Optional / Advanced Inputs

• Start Date: Date picker (Month/Year) to generate an accurate calendar-based payoff date.
• Extra Monthly Payment: Currency input added directly to principal reduction each period.
• One-Time Lump Sum: Currency input + specific payment period/month when the lump sum is applied.
• Recurring Fees / Escrow (Mortgage Mode): Monthly property tax, insurance, HOA fees, and PMI.


## Required Outputs

• Periodic Payment Amount (M): Highlighted primary metric (Principal & Interest, plus Total Monthly Outflow if escrow/fees are enabled).
• Total Interest Paid: Cumulative interest over the life of the loan.
• Total Cost of Loan: Principal + Total Interest + Upfront Fees.
• Payoff Date: Projected final payment month and year.
• Interest Saved & Time Saved: Displayed dynamically whenever extra payments are entered.
• Amortization Schedule (Table): Period-by-period breakdown showing: Period # / Date, Beginning Balance, Payment, Principal Paid, Interest Paid, Extra Payment, and Ending Balance.



