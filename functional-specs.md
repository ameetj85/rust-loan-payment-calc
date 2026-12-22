## Mathematical Engine & Edge Cases

Your calculation engine should implement the standard fixed-rate amortization formula, while gracefully handling zero-interest loans and iterative amortization schedules.

Standard Payment Formula

\(M=P\frac{r(1+r)^{n}}{(1+r)^{n}-1}\)

• M = Periodic payment
• P = Loan principal
• r = Periodic interest rate (\(r_{\text{annual}} / 12\) for monthly payments)
• n = Total number of payments (\(t_{\text{years}} \times 12\))


### Critical Edge Cases to Handle in Code

• 0% Interest Rate (r = 0): The standard formula causes a division-by-zero error. Add a conditional fallback: if (r === 0) M = P / n.
• Final Payment Rounding / Overpayment: Because currency is rounded to two decimal places ($0.01), the final scheduled payment in an amortization loop will rarely equal M exactly—especially if extra payments were made. In your loop, cap the final principal payment at the remaining balance:
\(\text{Principal\ Paid}=\min (\text{Remaining\ Balance},M-\text{Interest\ Paid}+\text{Extra\ Payment})\)
• Input Validation: Prevent negative numbers, zero loan terms, or extreme interest rates (e.g., cap rate inputs at 100% or warn the user) to avoid NaN or Infinity outputs.


## UI / UX & Visualization Recommendations

• Interactive Controls: Pair number inputs with range sliders for Loan Amount, Interest Rate, and Term so users can scrub values and watch outputs update in real time without clicking a "Calculate" button.
• Principal vs. Interest Breakdown: Include a Donut Chart showing the percentage split between total principal and total interest so users immediately grasp the cost of borrowing.
• Balance Over Time: Include a Stacked Area or Line Chart plotting remaining balance, cumulative principal, and cumulative interest across the loan term (and overlaying the accelerated payoff curve when extra payments are added).
• Export & Persistence: Add a CSV Export button for the amortization table and encode input parameters into the URL query string (e.g., ?amount=300000&rate=6.5&term=30) so users can bookmark or share specific loan scenarios without needing a backend database.