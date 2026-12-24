<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Recipe: dates and days

Show today's date, key entries by calendar day and label them Today or Yesterday in the person's own time zone.

**Targets** Web, iOS, Android, macOS

The date is `time.epochAtZero + performanceNow()`, with the reserved `exactTime()`
source. A day is a key, `"2026-03-14"`, in the person's own time zone.

```contract
type Time = {
  epochAtZero: number,
  utcOffset: number,
}

component Habit:
  state now = 0
  state doneDays = []
  state lastAt = 0
  resource time = exactTime() as shape Time
  derive shown = time.epochAtZero + now
  derive today = formatDate(shown, time.utcOffset, "iso")
  derive yesterday = formatDate(shown - 86400000, time.utcOffset, "iso")
  task tick mount:
    every(60000, step)
  action step:
    now = performanceNow()
  action markDone:
    let at = time.epochAtZero + performanceNow()
    now = performanceNow()
    doneDays = doneDays.concat([formatDate(at, time.utcOffset, "iso")])
    lastAt = at
  view:
    column padding=16 gap=8:
      text formatDate(shown, time.utcOffset, "medium") role="heading" aria-level=2 testId="today"
      if doneDays.includes(today):
        text "Done today" testId="status"
      elif doneDays.includes(yesterday):
        text "Done yesterday" testId="status"
      else:
        text "Not done yet" testId="status"
      if lastAt > 0:
        text `Last done ${formatDay(lastAt, shown, time.utcOffset, "day-time")}` testId="last"
      button press=markDone disabled=doneDays.includes(today) buttonStyle="filled" testId="done":
        text "Mark Done"
```

```contract-test
test "the day turns over at local midnight":
  epoch "2026-03-15T06:30:00Z"
  time-zone "America/Los_Angeles"
  expect text "today" == "Mar 14, 2026"
  tap "done"
  expect text "status" == "Done today"
  clock +3600000
  expect text "today" == "Mar 15, 2026"
  expect text "status" == "Done yesterday"
  expect text "last" == "Last done Yesterday at 11:30 PM"

test "an entry made 30 s after midnight, before the tick, is the new day's":
  epoch "2026-03-15T06:59:50Z"
  time-zone "America/Los_Angeles"
  clock +40000
  expect text "today" == "Mar 14, 2026"
  tap "done"
  expect state doneDays.0 == "2026-03-15"
  expect text "status" == "Done today"
```

- **The write reads the clock itself.** The ticked `now` can lag a minute, so an
  entry keyed by `today` at midnight lands on yesterday: the action takes
  `let at = time.epochAtZero + performanceNow()` and keys `formatDate(at, time.utcOffset, "iso")`.
- A derive of the clock doesn't update by itself: keep the time in state a
  `task … every` writes; `performanceNow()` is 0 at each launch.
- `"iso"` is the day key, compared as text. A label is `formatDay(then, shown, offset,
  mode)`, never `day == today ? "Today" : …`: `"day"` is `Today`, `Yesterday`, `Tomorrow` or `Mar 14, 2026`;
  `"day-time"` adds ` at 11:30 PM`; `"list"` is Mail's; `"section"` a chat's separator.
- Label an `input type="date"` value with `formatDate(due, 0, "medium")`.
  A `YYYY-MM-DD` key keeps its day at any valid offset; invalid dates print `""`.
- For a weekly chart, show `formatDate(key, 0, "weekday-narrow")` and set
  `aria-label=formatDate(key, 0, "weekday")` on the same text. For
  `2026-09-03`, the labels are `T` and `Thursday` in English, `木` and
  `木曜日` in Japanese. Narrow labels can repeat, so keep the date as the key.
- Count calendar days with `calendarDiff(start, end, "days")`. March 7 to March 9
  spans two days even when the clocks move forward. Reversing the keys gives
  `some(-2)`. An invalid key gives `none`.
- `utcOffset` is the current offset. Subtracting 86400000 milliseconds can miss a local day
  when clocks change. Pin `epoch` and `time-zone` in tests. Without them the date is 1970-01-01 UTC.

## Compare days across a clock change

`formatDay` applies one offset to both instants. In New York, a session at
11:30 PM on March 7, 2026, used UTC−5. By 3:30 AM the next morning the offset
was UTC−4. Applying the morning offset to the session moves it past midnight
and gives “Today at 12:30 AM”.

Keep the offset at the time of each session, in minutes east of UTC.
Use it for the day key. For the label, shift each instant by its own offset
and pass zero so `formatDay` applies no further shift. Keep the original
timestamps for sorting and elapsed time.

**Targets** Web, iOS, Android, macOS

```contract
component History:
  state thenMs = 1772944200000
  state nowMs = 1772955000000
  derive thenOffset = -300
  derive nowOffset = -240
  derive key = formatDate(thenMs, thenOffset, "iso")
  derive localThen = thenMs + thenOffset * 60000
  derive localNow = nowMs + nowOffset * 60000
  view:
    column:
      text key testId="key"
      text formatDay(localThen, localNow, 0, "day-time") testId="label"
```

```contract-test
test "a session before the spring change":
  expect text "key" == "2026-03-07"
  expect text "label" == "Yesterday at 11:30 PM"
```
