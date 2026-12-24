<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Recipe: money

Keep money as a whole number of cents, and format it only where it is displayed.

**Targets** Web, iOS, Android, macOS, Linux

Format cents with `formatNumber(dollars, "currency", "USD")`: `$1,481.47`, `-$5.00`, grouped and rounded to
the cent as `Intl.NumberFormat("en-US", {style: "currency", currency: "USD"})` prints it.

```contract
fn money(cents: number) -> string = formatNumber(cents / 100, "currency", "USD")

component Tip:
  state billCents = 148147
  state tipPercent = 18
  derive tipCents = round(billCents * tipPercent / 100)
  action setTip(p: number):
    tipPercent = p
  view:
    column padding=16 gap=8:
      row justify-content="space-between":
        text "Tip"
        text money(tipCents) font-variant-numeric="tabular-nums" testId="tip"
      row justify-content="space-between":
        text "Total"
        text money(billCents + tipCents) font-variant-numeric="tabular-nums" testId="total"
      row justify-content="space-between":
        text "Tip rate"
        text formatNumber(tipPercent / 100, "percent") testId="rate"
      row role="group" aria-label="Tip":
        button "15%" aria-pressed=(tipPercent == 15) press=setTip(15) testId="tip-15" flex=1
        button "18%" aria-pressed=(tipPercent == 18) press=setTip(18) testId="tip-18" flex=1
        button "20%" aria-pressed=(tipPercent == 20) press=setTip(20) testId="tip-20" flex=1
```

```contract-test
test "money is grouped and rounded to the cent":
  expect text "tip" == "$266.66"
  expect text "total" == "$1,748.13"
  expect text "rate" == "18%"
  tap "tip-20"
  expect text "total" == "$1,777.76"
```

- Store and send cents (`round(dollars * 100)` once, where the text is parsed): adding
  binary fractions drifts (`0.1 + 0.2`). Round each computed amount once, to a cent.
- `formatNumber(n, "currency", "<code>")` takes one of 24 currency codes as a literal (USD,
  EUR, GBP, JPY and others that `contract vocab formatNumber` lists). `formatNumber(n, "decimal")` is a
  grouped number (`1,234.5`), `formatNumber(n, "percent")` a percentage of a fraction
  (`0.256` is `26%`). Give either style a literal count from 0 to 100 for exactly that
  many fraction digits. In en-US, `formatNumber(249 / 250, "percent", 1)` gives `99.6%`.
  See [formatting by locale](../contract-grammar.md#formatting-by-locale) for host support.
  A non-finite number prints `""`.
- `formatDecimal(cents, 2)` is the exact, ungrouped form (`"1481.47"`) for a field's value.
  The web refuses it for a value that changes in the browser.
- Amounts that change in place take `font-variant-numeric="tabular-nums"`.
