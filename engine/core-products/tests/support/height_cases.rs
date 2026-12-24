// Keep each metric in its own plan. Another binding could otherwise supply
// a missing declaration to both the direct and mounted sites.
macro_rules! metric_pair {
    ($name:literal, $setup:literal, $expr:literal $(,)?) => {
        (
            $name,
            concat!(
                $setup,
                r#"  view:
    column font-size=20:
      button "Go" testId="go" press=change
      text "A" testId="direct" line-height="#,
                $expr,
                r#"
      if true:
        text "B" testId="mounted" line-height="#,
                $expr,
                "\n"
            ),
            "md",
            "sm",
        )
    };
}

pub const HEIGHTS: &[(&str, &str, &str, &str)] = &[
    (
        "direct-saved-leading",
        r#"component App:
  state height = "20px" persist
  action change:
    height = "space.md"
  view:
    column font-size=20:
      button "Go" testId="go" press=change
      text "A" testId="direct" line-height=height
"#,
        "space.md",
        "space.sm",
    ),
    (
        "persist-calc-leading",
        r#"component App:
  state height = "calc(2rem + 4px)" persist
  action change:
    height = "calc(3rem + 2px)"
  action vary:
    height = height == "20px" ? "30px" : "20px"
  view:
    column font-size=20:
      button "Go" testId="go" press=change
      button "Vary" press=vary
      text "A" testId="direct" line-height=height
      if true:
        text "B" testId="mounted" line-height=height
"#,
        " persist",
        "",
    ),
    (
        "mixed-first-leading",
        r#"component App:
  state height = "calc(2rem + 4px)" persist
  action vary:
    height = height == "20px" ? "30px" : "20px"
  action change:
    height = "calc(3rem + 2px)"
  view:
    column font-size=20:
      button "Go" testId="go" press=change
      button "Vary" press=vary
      text "A" testId="direct" line-height=height
      if true:
        text "B" testId="mounted" line-height=height
"#,
        " persist",
        "",
    ),
    (
        "branch-leading",
        r#"component App:
  state flag = false
  state a = "20px"
  state b = "20px"
  action change:
    flag = flag ? false : true
    a = "calc(3rem + 2px)"
    b = b == "20px" ? "calc(4rem + 3px)" : "calc(5rem + 1px)"
  view:
    column font-size=20:
      button "Go" testId="go" press=change
      text "A" testId="following" line-height=a
      text "B" testId="choice" line-height=b
"#,
        "calc(4rem + 3px)",
        "20px",
    ),
    (
        "helper-branch-leading",
        r#"fn leading(on: bool) -> string = on ? "calc(2rem + 4px)" : "calc(3rem + 2px)"
component App:
  state height = "20px"
  action change:
    height = leading(height == "20px")
  view:
    column font-size=20:
      button "Go" testId="go" press=change
      text "A" testId="direct" line-height=height
      if true:
        text "B" testId="mounted" line-height=height
"#,
        "calc(2rem + 4px)",
        "20px",
    ),
    (
        "owned-leading",
        r#"component App:
  view:
    column font-size=20:
      for item in [1] key=item:
        Meter()
component Meter:
  state height = "calc(2rem + 4px)"
  action change:
    height = "calc(3rem + 2px)"
  view:
    column:
      button "Go" testId="go" press=change
      text "A" testId="owned" line-height=height
"#,
        "calc(2rem + 4px)",
        "20px",
    ),
    (
        "invalid-choice-leading",
        r#"component App:
  state height = "20px"
  action change:
    height = "1.5"
  view:
    column font-size=20:
      button "Go" testId="go" press=change
      text "Choice" testId="direct" line-height=height
"#,
        r#"height = "1.5""#,
        r#"height = "24px""#,
    ),
    (
        "invalid-sibling-leading",
        r#"component App:
  state height = "20px"
  action change:
    height = "1.5"
  view:
    column font-size=20:
      button "Go" testId="go" press=change
      text "Choice" testId="direct" line-height=height
      if height == "20px":
        text "Other"
"#,
        r#"height = "1.5""#,
        r#"height = "24px""#,
    ),
    metric_pair!(
        "local-helper-leading",
        r#"fn named(s: string, unused: string) -> string = `space.${s}`
component App:
  state height = "26px"
  state note = ""
  action change:
    let saved = height
    note = saved
    height = named("md", "lg")
"#,
        "height",
    ),
    metric_pair!(
        "branch-helper-leading",
        r#"fn named(s: string, on: bool) -> string = on ? `space.${s}` : "20px"
component App:
  state height = "26px"
  action change:
    height = named("md", height == "26px")
"#,
        "height",
    ),
    metric_pair!(
        "open-helper-leading",
        r#"fn named(s: string) -> string = `space.${s}`
component App:
  state height = "26px"
  action change:
    height = named("md")
"#,
        "height",
    ),
    metric_pair!(
        "saved-helper-leading",
        r#"fn named(s: string, on: bool) -> string = on ? `space.${s}` : "20px"
component App:
  state height = "26px"
  action change:
    let next = named("md", height == "26px")
    height = next
"#,
        "height",
    ),
    metric_pair!(
        "saved-branch-leading",
        r#"component App:
  state height = "26px"
  action change:
    let next = height == "26px" ? "space.md" : "20px"
    height = next
"#,
        "height",
    ),
    metric_pair!(
        "reused-leading",
        r#"fn same(on: bool, value: string) -> string = on ? value : value
component App:
  state height = "26px"
  action change:
    let on = height != "26px"
    let first = same(on, same(on, same(on, "20px")))
    let second = same(on, same(on, first))
    height = on ? second : "space.md"
"#,
        "height",
    ),
    metric_pair!(
        "guard-local-leading",
        r#"component App:
  state height = "26px"
  state a = true
  state b = true
  action change:
    let next = "space.md"
    height = a && b ? next : "20px"
    a = !a
"#,
        "height",
    ),
    metric_pair!(
        "argument-leading",
        r#"fn named(s: string) -> string = `space.${s}`
component App:
  state tall = true
  action change:
    tall = !tall
"#,
        r#"named(tall ? "md" : "sm")"#,
    ),
    metric_pair!(
        "optional-leading",
        r#"component App:
  state size = some("space.md")
  action change:
    size = size == none ? some("space.sm") : none
"#,
        r#"(match size { case some(h) => h, case none => "20px" })"#,
    ),
    metric_pair!(
        "rotate-guard-leading",
        r#"component App:
  state a = some(1)
  state b = some(2)
  state c = some(3)
  state d = some(4)
  state e = some(5)
  state f = some(6)
  state g = some(7)
  state height = "26px" persist
  action change:
    let temp = a
    a = b
    b = c
    c = d
    d = e
    e = f
    f = g
    g = temp
    height = "space.md"
"#,
        r#"(match a { case some(n) => height, case none => "20px" })"#,
    ),
    metric_pair!(
        "conditional-setting-leading",
        r#"component App:
  state height = "space.md" persist
  state tall = true
  action change:
    tall = !tall
    height = "space.sm"
"#,
        r#"(tall ? height : "20px")"#,
    ),
    metric_pair!(
        "derived-setting-leading",
        r#"fn named(s: string) -> string = `space.${s}`
component App:
  state size = "md" persist
  state tall = true
  derive measured = named(size)
  action change:
    tall = !tall
    size = "sm"
"#,
        r#"(tall ? measured : "20px")"#,
    ),
    metric_pair!(
        "copied-leading",
        r#"component App:
  state height = "26px"
  state source = "space.md" persist
  action change:
    let next = source
    let matches = [source].map((item, i) => i == 0 && item != "").filter((keep, i) => keep)
    height = matches.length > 0 ? next : "20px"
    source = "space.sm"
"#,
        "height",
    ),
    metric_pair!(
        "stack-prefix-leading",
        r#"component App:
  state height = "26px" persist
  state mode = "large"
  action change:
    height = "space." + (mode == "large" ? "md" : "sm")
    mode = mode == "large" ? "small" : "large"
"#,
        "height",
    ),
    metric_pair!(
        "swap-leading",
        r#"component App:
  state a = "space.md" persist
  state b = "20px"
  action change:
    let t = a
    a = b
    b = t
"#,
        r#"(a != "" ? b : "24px")"#,
    ),
    metric_pair!(
        "choice-helper-leading",
        r#"fn named(s: string) -> string = `space.${s}`
component App:
  state tall = false
  action change:
    tall = !tall
"#,
        r#"(tall ? named("md") : "20px")"#,
    ),
    metric_pair!(
        "live-choice-leading",
        r#"component App:
  state height = "20px" persist
  state tall = false
  action change:
    tall = !tall
"#,
        r#"(tall ? "space.md" : height)"#,
    ),
    metric_pair!(
        "live-other-leading",
        r#"component App:
  state height = "20px" persist
  state tall = true
  action change:
    tall = !tall
"#,
        r#"(tall ? height : "space.md")"#,
    ),
    (
        "number-helper-leading",
        r#"fn leading(s: string) -> number = 1.5
component App:
  view:
    column font-size=20:
      text "A" testId="direct" line-height=leading("a" + "b")
      if true:
        text "B" testId="mounted" line-height=leading("a" + "b")
"#,
        "1.5",
        "2.5",
    ),
    metric_pair!(
        "metric-choice-leading",
        r#"component App:
  state tall = true
  action change:
    tall = !tall
"#,
        r#"(tall ? "space.md" : "20px")"#,
    ),
    (
        "direct-helper-leading",
        r#"fn named(s: string) -> string = `space.${s}`
component App:
  view:
    text "A" testId="direct" line-height=named("md")
"#,
        "md",
        "sm",
    ),
    (
        "restored-leading",
        r#"component App:
  state height = "20px" persist
  state visible = false
  action reveal:
    visible = true
  view:
    column font-size=20:
      button "Go" testId="go" press=reveal
      text "A" testId="direct" line-height=height
      if visible:
        text "B" testId="mounted" line-height=height
"#,
        " persist",
        "",
    ),
    (
        "base-helper-leading",
        r#"fn named(s: string) -> string = `space.${s}`
fn offset(s: string) -> string = `calc(2rem + space.${s})`
component App:
  state visible = false
  action show:
    visible = true
  view:
    column font-size=20:
      button "Go" press=show testId="go"
      text "Literal" testId="literal" line-height="space.md"
      text "Direct" testId="direct" line-height=named("md")
      text "Calculated" testId="calculated" line-height=offset("md")
      if visible:
        text "First" testId="mounted" line-height=named("md")
        text "Second" testId="more" line-height=offset("md")
"#,
        "md",
        "sm",
    ),
    metric_pair!(
        "two-fragments-leading",
        r#"component App:
  state height = "26px" persist
  state mode = "large"
  action change:
    let big = mode == "large"
    height = (big ? "space." : "space.s") + (big ? "md" : "m")
    mode = mode == "large" ? "small" : "large"
"#,
        "height",
    ),
    metric_pair!(
        "statement-leading",
        r#"component App:
  state height = "26px" persist
  state flag = true
  action change:
    if flag:
      height = "space.md"
    else:
      height = "space.sm"
    flag = !flag
"#,
        "height",
    ),
    metric_pair!(
        "match-leading",
        r#"component App:
  state height = "26px" persist
  state entry = some("space.md")
  action change:
    match entry:
      some(v):
        height = v
      none:
        height = "space.sm"
    entry = none
"#,
        "height",
    ),
    (
        "prop-leading",
        r#"component App:
  state count = 0
  action bump(n: number):
    count = count + n
  view:
    column:
      Control(label="go", target="direct", go=bump)
      Control(label="other", target="other-target", go=bump)
component Control:
  props:
    label: string
    target: string
    go: action(number)
  state height = "26px"
  action forward:
    go(1)
    height = "space." + (height == "26px" ? "md" : "sm")
  view:
    column:
      text label testId=target line-height=height
      button "Forward" testId=label press=forward
"#,
        "md",
        "sm",
    ),
    metric_pair!(
        "after-if-leading",
        r#"component App:
  state height = "26px" persist
  state flag = true
  state n = 0
  action change:
    if flag:
      n = 1
    else:
      n = 2
    height = "space." + (flag ? "md" : "sm")
    flag = !flag
"#,
        "height",
    ),
];
