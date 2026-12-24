/-
The executable semantics of expressions and statements.

`eval` and `exec` are the interpreters; `Contract.Big` gives the same
semantics as inductive big-step relations and proves the two agree. The
runner (`runner/src/vm.rs`) is what this is tested against: every rule
here names the behaviour of the opcode sequence the compiler emits for the
construct (`contract/lower/src/expr.rs`, `stmts.rs`).
-/
import Contract.Syntax
import Contract.Value
import Contract.Route
import Contract.Format
import Contract.Trig
import Contract.Sort

namespace Contract

/-- Bound names, innermost first: action parameters, `let`s, a `match`'s
binding, an `each` row's item and index, a callback's parameters. -/
abbrev Locals := List (String × Value)

def lookup (x : String) : List (String × Value) → Option Value
  | [] => .none
  | (y, v) :: rest => if x == y then .some v else lookup x rest

/-- Everything an expression may read besides its locals. `derives` and
`resources` hold what has settled so far in this update; a read of one not
yet there is `pending`. `rows` are the row slots of the rows in force.
`idle` names the resources whose `when` was false when they settled (LLP
1161.002 D2). -/
structure Env where
  prog : Program
  slots : List (String × Value)
  derives : List (String × Value) := []
  resources : List (String × Value) := []
  rows : List (String × Value) := []
  now : F64 := 0
  idle : List String := []
  deriving Inhabited

namespace Env

/-- A component-level name, in the order the checker's component scope
lists them: states, derives, resources, mutations. -/
def global (env : Env) (x : String) : Result Value :=
  match env.prog.states.find? (·.name == x) with
  | .some st =>
    match st.owner with
    | .none => (lookup x env.slots).elim (.error (.unbound x)) .ok
    | .some _ => (lookup x env.rows).elim (.error (.refused s!"row slot `{x}` read outside its row")) .ok
  | .none =>
    if env.prog.derives.any (·.name == x) then
      (lookup x env.derives).elim (.error .pending) .ok
    else if env.prog.resources.any (·.name == x) then
      (lookup x env.resources).elim (.error .pending) .ok
    else if env.prog.mutations.any (·.name == x) then
      (lookup x env.slots).elim (.error (.unbound x)) .ok
    else .error (.unbound x)

def shape (env : Env) (s : String) : Option Shape := env.prog.shapes.find? (·.name == s)

def fieldIndex (env : Env) (s field : String) : Option Nat :=
  (env.shape s).bind fun sh => sh.fields.findIdx? (·.name == field)

end Env

/-- `includes`: text in text, or by SameValueZero a string, number or bool
in a list (LLP 1088 §9.1), as JavaScript's `includes` of each. -/
def includesOf : Value → Value → Result Value
  | .str a, .str b => .ok (.bool (Str.includes a b))
  | .list xs, x => .ok (.bool (xs.any (Value.sameValueZero · x)))
  | _, _ => .error (.type "`includes` of arguments it does not take")

/-- `slice`: text's code units (LLP 1088 D2), or a list's items (§9.1),
each index clamped as JavaScript's `slice` clamps it. -/
def sliceOf : Value → F64 → F64 → Result Value
  | .str s, a, b => .ok (.str (Str.slice s a b))
  | .list xs, a, b =>
    let f := Str.clampIndex a xs.length
    .ok (.list ((xs.drop f).take (Str.clampIndex b xs.length - f)))
  | _, _, _ => .error (.type "`slice` of arguments it does not take")

/-- A position as `indexOf` answers it: `-1` for none. -/
def positionOf : Option Nat → F64
  | .some i => F64.ofNat i
  | .none => -(F64.ofNat 1)

/-- `indexOf`: text in text, in UTF-16 code units, or by IsStrictlyEqual a
string, number or bool in a list (LLP 1088 §9.1), as JavaScript's
`indexOf` of each. -/
def indexOfOf : Value → Value → Result Value
  | .str a, .str b => .ok (.num (positionOf (Str.indexOf a b)))
  | .list xs, x => .ok (.num (positionOf (xs.findIdx? (Value.strictEq · x))))
  | _, _ => .error (.type "`indexOf` of arguments it does not take")

/-- A localized entry's string in the format locale `loc`, from the record
of the table it names among `tables` (`Format.recordOf`); refused as
unsupported when no table has one, or `k` refuses its arguments. -/
def inLocale (tables : Format.Tables) (loc : String)
    (k : Format.Record → Option String → Option String) : Result Value :=
  match (Format.recordOf tables loc).bind fun (r, c) => k r c with
  | .some s => .ok (.str s)
  | .none => .error (.unsupported s!"a format in `{loc}`, which no table's format data names")

private def weekdayIndex (v : Value) (offset : F64) : Option Nat :=
  let wall := match v with
    | .num e => Format.wallMs e offset
    | .str k => Format.dayKeyWall k offset
    | _ => .none
  wall.map fun w => (Int.emod (Format.floorInt (w / 86400000) + 4) 7).toNat

private def weekday (tables : Format.Tables) (v : Value) (offset : F64)
    (narrow : Bool) (loc : String) : Result Value :=
  let index := weekdayIndex v offset
  if loc = "" then
    let name := index.elim "" fun i => Format.weekdays.getD i ""
    .ok (.str (if narrow then (name.take 1).toString else name))
  else
    inLocale tables loc fun r _ =>
      .some (index.elim "" (Format.itemOf r (if narrow then 38 else 16)))

/-- Keep the localized and fixed-digit fallback separate: generating a splitter
for all 34 overlapping format arms exceeds Lean 4.31.0's default heartbeat budget. -/
private def formattingOther (tables : Format.Tables) (f : String) (args : List Value) : Result Value :=
  match f, args with
  -- LLP 1054.000.003 D6: in a table's locale.
  | "formatDate", [v, .num o, .str "weekday", .str loc] => weekday tables v o false loc
  | "formatDate", [v, .num o, .str "weekday-narrow", .str loc] => weekday tables v o true loc
  | "formatTime", [.num e, .num o, .str "short", .str loc] =>
    inLocale tables loc fun r c => .some ((Format.wallMs e o).elim "" (Format.timeIn r · c))
  | "formatTime", [.num e, .num o, .str "2-digit", .str loc] =>
    inLocale tables loc fun r c => .some ((Format.wallMs e o).elim "" (Format.timeIn r · c true))
  | "formatDate", [.num e, .num o, .str "month-day", .str loc] =>
    inLocale tables loc fun r _ => .some ((Format.wallMs e o).elim "" (Format.dateIn r · 30 31))
  | "formatDate", [.str k, .num o, .str "month-day", .str loc] =>
    inLocale tables loc fun r _ => .some ((Format.dayKeyWall k o).elim "" (Format.dateIn r · 30 31))
  | "formatDate", [.num e, .num o, .str "medium", .str loc] =>
    inLocale tables loc fun r _ => .some ((Format.wallMs e o).elim "" (Format.dateIn r · 10 11))
  | "formatDate", [.num e, .num o, .str "month-year", .str loc] =>
    inLocale tables loc fun r _ => .some ((Format.wallMs e o).elim "" (Format.dateIn r · 12 13))
  | "formatDate", [.num e, .num o, .str "iso", .str loc] =>
    inLocale tables loc fun _ _ => .some (Format.formatIsoDate e o)
  | "formatDate", [.str k, .num o, .str "medium", .str loc] =>
    inLocale tables loc fun r _ => .some ((Format.dayKeyWall k o).elim "" (Format.dateIn r · 10 11))
  | "formatDate", [.str k, .num o, .str "month-year", .str loc] =>
    inLocale tables loc fun r _ => .some ((Format.dayKeyWall k o).elim "" (Format.dateIn r · 12 13))
  | "formatDate", [.str k, .num o, .str "iso", .str loc] =>
    inLocale tables loc fun _ _ => .some ((Format.dayKeyWall k o).elim "" (Format.formatIsoDate · 0))
  | "formatDay", [.num t, .num n, .num o, .str mode, .str loc] =>
    if mode = "day" ∨ mode = "day-time" ∨ mode = "list" ∨ mode = "section" then
      inLocale tables loc fun r c => .some (Format.dayIn r c t n o mode)
    else .error (.unsupported "`formatDay` of a mode it does not take")
  | "formatNumber", [.num n, .str "compact", _, .str loc] =>
    inLocale tables loc fun r _ => .some (Format.compactIn r n)
  | "formatNumber", [.num n, .str style, .str code, .str loc] =>
    inLocale tables loc fun r _ => Format.styledIn r n style code
  | "formatNumber", [.num n, .str style, .num d, .str loc] =>
    match Format.digitsOf d 100 with
    | .some k => inLocale tables loc fun r _ => Format.styledIn r n style "" (.some k)
    | .none => .error (.unsupported "`formatNumber` of digits it does not take")
  -- LLP 1102 §3.2: `digits` a whole-number literal the compiler admitted.
  | "toFixed", [.num x, .num d] =>
    match Format.digitsOf d 100 with
    | .some k => .ok (.str (Format.toFixed x k))
    | .none => .error (.unsupported "`toFixed` of digits it does not take")
  | "formatDecimal", [.num x, .num d] =>
    match Format.digitsOf d 20 with
    | .some k => .ok (.str (Format.formatDecimal x k))
    | .none => .error (.unsupported "`formatDecimal` of digits it does not take")
  | f, _ => .error (.unsupported s!"roster entry `{f}` of arguments it does not take")

/-- A format entry on evaluated arguments, a localized entry's format
locale last (LLP 1054.000.003 D6): `""` is `en-US`, another a table's data.
A style the compiler would have refused is refused as unsupported. -/
def formatting (tables : Format.Tables) (f : String) (args : List Value) : Result Value :=
  match f, args with
  | "formatTime", [.num e, .num o, .str "short", .str ""] => .ok (.str (Format.formatTime e o))
  | "formatTime", [.num e, .num o, .str "2-digit", .str ""] => .ok (.str (Format.formatTime e o true))
  | "formatDate", [.num e, .num o, .str "month-day", .str ""] => .ok (.str (Format.formatMonthDay e o))
  | "formatDate", [.str k, .num o, .str "month-day", .str ""] =>
    .ok (.str ((Format.dayKeyWall k o).elim "" (Format.formatMonthDay · 0)))
  | "formatDate", [.num e, .num o, .str "medium", .str ""] => .ok (.str (Format.formatDate e o false))
  | "formatDate", [.num e, .num o, .str "month-year", .str ""] => .ok (.str (Format.formatDate e o true))
  | "formatDate", [.num e, .num o, .str "iso", .str ""] => .ok (.str (Format.formatIsoDate e o))
  | "formatDate", [.str k, .num o, .str "medium", .str ""] =>
    .ok (.str ((Format.dayKeyWall k o).elim "" (Format.formatDate · 0 false)))
  | "formatDate", [.str k, .num o, .str "month-year", .str ""] =>
    .ok (.str ((Format.dayKeyWall k o).elim "" (Format.formatDate · 0 true)))
  | "formatDate", [.str k, .num o, .str "iso", .str ""] =>
    .ok (.str ((Format.dayKeyWall k o).elim "" (Format.formatIsoDate · 0)))
  -- LLP 1116.020 D8: a day's label, relative to the `now` the app passes.
  | "formatDay", [.num t, .num n, .num o, .str "day", .str ""] => .ok (.str (Format.formatDay t n o "day"))
  | "formatDay", [.num t, .num n, .num o, .str "day-time", .str ""] => .ok (.str (Format.formatDay t n o "day-time"))
  | "formatDay", [.num t, .num n, .num o, .str "list", .str ""] => .ok (.str (Format.formatDay t n o "list"))
  | "formatDay", [.num t, .num n, .num o, .str "section", .str ""] => .ok (.str (Format.formatDay t n o "section"))
  | "formatNumber", [.num n, .str "compact", _, .str ""] => .ok (.str (Format.compact n))
  -- LLP 1116 D8: `decimal`, `percent`, and `currency` with its code; a
  -- `decimal` or `percent` with a digit count the compiler admitted.
  | "formatNumber", [.num n, .str style, .num d, .str ""] =>
    match (Format.digitsOf d 100).bind (Format.styled n style "" ·) with
    | .some s => .ok (.str s)
    | .none => .error (.unsupported "`formatNumber` of digits it does not take")
  | "formatNumber", [.num n, .str style, .str code, .str ""] =>
    match Format.styled n style code with
    | .some s => .ok (.str s)
    | .none => .error (.unsupported "`formatNumber` of a style or code it does not take")
  | f, args => formattingOther tables f args

/-- The name/value pairs of a `t` call: one list (the VM's) or the
arguments themselves (the embedding's); a value that is not a string
fills nothing. -/
def pairStrs (rest : List Value) : List (Option String) :=
  let pairs := match rest with
    | [.list ps] => ps
    | ps => ps
  pairs.map fun | .str s => Option.some s | _ => Option.none

/-- `t(locale, key, pairs)`: the VM's call has the name/value pairs as one
list, the embedding's (`contract lean`) as the arguments after the key. A
key no table has traps. -/
def text (tables : Format.Tables) (args : List Value) : Result Value :=
  match args with
  | .str loc :: .str key :: rest =>
    match Format.text tables loc key (pairStrs rest) with
    | .some s => .ok (.str s)
    | .none => .error (.refused s!"no table has the text `{key}`")
  | _ => .error (.unsupported "`t` of arguments it does not take")

theorem inLocale_str {tables loc k v} (h : inLocale tables loc k = .ok v) : ∃ s, v = .str s := by
  unfold inLocale at h; split at h <;> simp at h; exact ⟨_, h.symm⟩

theorem inLocale_err {tables loc k e} (h : inLocale tables loc k = .error e) : ∃ w, e = .unsupported w := by
  unfold inLocale at h; split at h <;> simp at h; exact ⟨_, h.symm⟩

private theorem formattingOther_str {tables f args v}
    (h : formattingOther tables f args = .ok v) : ∃ s, v = .str s := by
  unfold formattingOther at h
  split at h <;> (try unfold weekday at h) <;> (try split at h) <;> (try simp at h) <;>
    first | exact ⟨_, h.symm⟩ | exact inLocale_str h

private theorem formattingOther_err {tables f args e}
    (h : formattingOther tables f args = .error e) : ∃ w, e = .unsupported w := by
  unfold formattingOther at h
  split at h <;> (try unfold weekday at h) <;> (try split at h) <;> (try simp at h) <;>
    first | exact ⟨_, h.symm⟩ | exact inLocale_err h

theorem formatting_str {tables f args v} (h : formatting tables f args = .ok v) : ∃ s, v = .str s := by
  unfold formatting at h
  split at h <;> (try split at h) <;> (try simp at h) <;>
    first | exact ⟨_, h.symm⟩ | exact formattingOther_str h

theorem text_str {tables args v} (h : text tables args = .ok v) : ∃ s, v = .str s := by
  unfold text at h; split at h
  · split at h <;> simp at h; exact ⟨_, h.symm⟩
  · simp at h

theorem formatting_err {tables f args e} (h : formatting tables f args = .error e) :
    ∃ w, e = .unsupported w := by
  unfold formatting at h
  split at h <;> (try split at h) <;> (try simp at h) <;>
    first | exact ⟨_, h.symm⟩ | exact formattingOther_err h

theorem text_err {tables args e} (h : text tables args = .error e) :
    (∃ w, e = .refused w) ∨ ∃ w, e = .unsupported w := by
  unfold text at h; split at h
  · split at h <;> simp at h; exact .inl ⟨_, h.symm⟩
  · simp at h; exact .inr ⟨_, h.symm⟩

/-- The router's roster entries (LLP 1038), over the program's route table.
Other names and malformed router arguments retain the roster's unsupported refusal. -/
def routing (env : Env) (f : String) (args : List Value) : Result Value :=
  match f, args with
  | "open", [r, .str l] => Route.verb env.prog.routes r (Route.open env.prog.routes · l)
  | "push", [r, .str l] => Route.verb env.prog.routes r (Route.push env.prog.routes · l)
  | "replace", [r, .str l] => Route.verb env.prog.routes r (Route.replaceEntity env.prog.routes · l)
  | "back", [r] => Route.verb env.prog.routes r (.ok ∘ Route.back)
  | "dismiss", [r] => Route.verb env.prog.routes r (.ok ∘ Route.dismiss env.prog.routes)
  | "select", [r, .str n] => Route.verb env.prog.routes r (Route.select · n)
  | "go", [r, .str l] => Route.verb env.prog.routes r (Route.go env.prog.routes · l)
  | "reset", [r, .str l] => Route.verb env.prog.routes r (Route.reset env.prog.routes · l)
  | "stack", [r] => Route.read env.prog.routes r fun x =>
      Option.some (.list ((Route.stack x).map (Route.entryValue env.prog.routes)))
  | "top", [r] => Route.read env.prog.routes r fun x => (Route.top x).map (Route.entryValue env.prog.routes)
  | "depth", [r] => Route.read env.prog.routes r fun x => Option.some (.num (F64.ofNat (Route.depth x)))
  | "params", [r, .str n] => Route.read env.prog.routes r fun x =>
      Option.some (.list ((Route.params x n).map .str))
  | "searchParam", [e, .str n] =>
    match Route.entryOf env.prog.routes e with
    | .some en => .ok (.str (Route.searchParam en.url n))
    | .none => .error (.refused "`searchParam` of a value that is not an entry")
  | "fragment", [e] =>
    match Route.entryOf env.prog.routes e with
    | .some en => .ok (.str en.fragment)
    | .none => .error (.refused "`fragment` of a value that is not an entry")
  | "encodeRouteSegment", [.str s] =>
    match Route.encodeRouteSegment s with
    | .some t => .ok (.str t)
    | .none => .error (.refused "a path parameter cannot be empty, `.` or `..`")
  | "path", .str name :: vs => Route.pathValue env.prog.routes name vs
  | f, _ => .error (.unsupported s!"roster entry `{f}`")

/-- A roster entry applied to evaluated arguments. `map` and `filter` are
not here: their callback is evaluated by `eval`. -/
def stdlib (env : Env) (f : String) (args : List Value) : Result Value :=
  match f, args with
  | "performanceNow", [] => .ok (.num env.now)
  | "length", [.list xs] => .ok (.num (F64.ofNat xs.length))
  | "length", [.str s] => .ok (.num (F64.ofNat (Str.utf16Length s)))
  | "isEmpty", [.list xs] => .ok (.bool xs.isEmpty)
  | "isEmpty", [.str s] => .ok (.bool s.isEmpty)
  | "toString", [v] => Value.str <$> v.display
  | "floor", [.num x] => .ok (.num x.floor)
  | "max", [.num a, .num b] => .ok (.num (Number.jsMax a b))
  | "min", [.num a, .num b] => .ok (.num (Number.jsMin a b))
  | "first", [.list xs] => .ok (match xs with | [] => .none | x :: _ => .some x)
  | "at", [.list xs, .num i] =>
    let i := if Number.isNaN i then 0 else Number.trunc i
    let len := F64.ofNat xs.length
    let j := if i < 0 then len + i else i
    if 0 ≤ j && j < len then
      .ok (match xs[j.toNat]? with | .some v => .some v | .none => .none)
    else .ok .none
  | "includes", [a, b] => includesOf a b
  | "startsWith", [.str a, .str b] => .ok (.bool (Str.startsWith a b))
  | "endsWith", [.str a, .str b] => .ok (.bool (Str.endsWith a b))
  | "trim", [.str s] => .ok (.str (Str.trim s))
  | "encodeURIComponent", [.str s] => .ok (.str (encodeURIComponent s))
  | "join", [.list xs, .str sep] =>
    match xs with
    | [.str s] => .ok (.str s)
    | _ => do
      let parts ← xs.mapM fun
        | v@(.str _) | v@(.num _) | v@(.bool _) => v.display
        | _ => .error (.type "join of an item that is not a string, number or bool")
      .ok (.str (sep.intercalate parts))
  -- LLP 1088 D2: over UTF-16 code units, well formed. `toLowerCase` and
  -- `toUpperCase` are left out (their case tables are Unicode's).
  | "slice", [v, .num a, .num b] => sliceOf v a b
  | "replaceAll", [.str s, .str find, .str w] => .ok (.str (Str.replaceAll s find w))
  -- LLP 1088 §9.1: JavaScript's `Array.prototype.concat`.
  | "concat", [.list xs, .list ys] => .ok (.list (xs ++ ys))
  -- LLP 1088 §9.1: `indexOf` and `split` as JavaScript's.
  | "indexOf", [a, b] => indexOfOf a b
  | "split", [.str s, .str sep] => .ok (.list ((Str.split s sep).map .str))
  -- Formatting and localized text (`Contract.Format`).
  | "formatTime", vs => formatting env.prog.strings "formatTime" vs
  | "formatDate", vs => formatting env.prog.strings "formatDate" vs
  | "formatDay", vs => formatting env.prog.strings "formatDay" vs
  | "formatNumber", vs => formatting env.prog.strings "formatNumber" vs
  | "t", vs => text env.prog.strings vs
  -- LLP 1102 §3.2: `round` is JavaScript's `Math.round`, a half up.
  | "ceil", [.num x] => .ok (.num x.ceil)
  | "round", [.num x] => .ok (.num x.jsRound)
  -- LLP 1102 §3.1, §3.4: a number or a date difference read from text.
  | "parseNumber", [.str s] => .ok (match Str.parseNumber s with | .some n => .some (.num n) | .none => .none)
  | "calendarDiff", [.str a, .str b, .str u] =>
    if u = "years" ∨ u = "months" ∨ u = "days" then
      .ok (match Str.calendarDiff a b u with
        | .some n => .some (.num (if n < 0 then -(F64.ofNat n.natAbs) else F64.ofNat n.natAbs))
        | .none => .none)
    else .error (.unsupported "`calendarDiff` of a unit it does not take")
  | "toFixed", vs => formatting env.prog.strings "toFixed" vs
  | "formatDecimal", vs => formatting env.prog.strings "formatDecimal" vs
  | "sin", [.num x] => .ok (.num x.sin)
  | "cos", [.num x] => .ok (.num x.cos)
  | "sum", [.list xs] =>
    match Value.sum xs with
    | .some n => .ok (.num n)
    | .none => .error (.type "`sum` of an item that is not a number")
  -- LLP 1116.016 §5: the roster's half of `sortBy`, on the items, their keys
  -- (a `map` of the callback) and whether it is descending.
  | "sortBy", [.list xs, .list ks, .bool d] => sortByKeys xs ks d
  -- LLP 1017.003 §Refused: the whole numbers below `n`. Any
  -- other count does not fit, which the runner traps; a count past the
  -- runner's list bound is outside the semantics (LLP 1090 D8), so none
  -- is built here.
  | "range", [.num n] =>
    if n.isFinite && n.floor == n && F64.le 0 n then
      if n.toNat ≤ 65536 then .ok (.list ((List.range n.toNat).map fun i => .num (F64.ofNat i)))
      else .error (.unsupported "`range` past the list bound")
    else .error (.refused "`range` of a count that is not a whole number at least 0")
  -- LLP 1017.003 §Refused: `Array.prototype.flat()`, depth 1.
  | "flat", [.list xss] =>
    match Value.flat xss with
    | .some ys => .ok (.list ys)
    | .none => .error (.type "`flat` of an item that is not a list")
  | "length", _ | "isEmpty", _ | "floor", _ | "max", _ | "min", _ | "first", _ | "at", _
  | "includes", _ | "startsWith", _ | "endsWith", _ | "trim", _ | "join", _
  | "encodeURIComponent", _ | "slice", _ | "replaceAll", _ | "concat", _ | "indexOf", _
  | "sin", _ | "cos", _ | "sum", _ | "sortBy", _ | "range", _ | "flat", _
  | "split", _ | "ceil", _ | "round", _ | "parseNumber", _ | "calendarDiff", _ =>
    .error (.type s!"`{f}` of arguments it does not take")
  | f, vs => routing env f vs

/-- A binary operator other than `and`/`or`, on evaluated operands. `+`
concatenates two strings and adds two numbers (the compiler picks `Concat`
by the left operand's static type). -/
def binop (op : BinOp) (a b : Value) : Result Value :=
  let num2 (f : F64 → F64 → Value) : Result Value :=
    match a, b with
    | .num x, .num y => .ok (f x y)
    | _, _ => .error (.type "arithmetic or comparison on values that are not numbers")
  match op with
  | .add =>
    match a, b with
    | .str x, .str y => .ok (.str (x ++ y))
    | .str _, _ => .error (.type "concatenation of a value that is not a string")
    | _, _ => num2 fun x y => .num (x + y)
  | .sub => num2 fun x y => .num (x - y)
  | .mul => num2 fun x y => .num (x * y)
  | .div => num2 fun x y => .num (x / y)
  | .rem => num2 fun x y => .num (Number.fmod x y)
  -- Two strings compare by UTF-16 code units (LLP 1088 D1).
  | .lt => match a, b with | .str x, .str y => .ok (.bool (Str.lt x y)) | _, _ => num2 fun x y => .bool (x < y)
  | .le => match a, b with | .str x, .str y => .ok (.bool !(Str.lt y x)) | _, _ => num2 fun x y => .bool (x ≤ y)
  | .gt => match a, b with | .str x, .str y => .ok (.bool (Str.lt y x)) | _, _ => num2 fun x y => .bool (x > y)
  | .ge => match a, b with | .str x, .str y => .ok (.bool !(Str.lt x y)) | _, _ => num2 fun x y => .bool (x ≥ y)
  | .eq => (Value.equal a b).elim (.error (.type "`==` on values of two types")) (.ok ∘ .bool)
  | .ne => (Value.equal a b).elim (.error (.type "`!=` on values of two types")) (fun e => .ok (.bool !e))
  | .and | .or => .error (.type "short-circuit operator evaluated strictly")

/-- `sortBy`'s direction, a literal: ascending unless `"desc"`. -/
def sortDir : List Expr → Result Bool
  | [] => .ok false
  | [.str "asc"] => .ok false
  | [.str "desc"] => .ok true
  | _ => .error (.type "a `sortBy` direction that is not \"asc\" or \"desc\"")

/-- Bind a callback's parameters to an item and its index. -/
def bindParams (ps : List String) (item : Value) (i : Nat) (ls : Locals) : Locals :=
  match ps with
  | [] => ls
  | [p] => (p, item) :: ls
  | p :: q :: _ => (q, .num (F64.ofNat i)) :: (p, item) :: ls

/-- The expression written for field `f`, if any. -/
def lookupField (f : String) : List (String × Expr) → Option Expr
  | [] => .none
  | (g, e) :: rest => if f == g then .some e else lookupField f rest

/-- Fuel ran out: the interpreter's depth bound, never reached by a
program the compiler accepts at the fuel `run` gives (`Contract.fuel`). -/
def outOfFuel : Err := .refused "out of fuel"

/-- A prop binding's value, or `none` when its evaluation is refused (other
than for fuel): the runner unsets a prop or style binding that traps and
goes on (LLP 1017.003 D3). -/
def unsetRefused {α} : Result α → Result (Option α)
  | .ok a => .ok (.some a)
  | .error (.refused w) => if w == "out of fuel" then .error (.refused w) else .ok .none
  | .error e => .error e

/-- Enough fuel for any evaluation the runner's own bounds admit. -/
def fuel : Nat := 1 <<< 24

mutual

/-- Evaluate an expression. `inFn` hides the component's names: a `fn`
body sees only its parameters (LLP 1017 P5). -/
def eval : Nat → Env → Bool → Locals → Expr → Result Value
  | 0, _, _, _, _ => .error outOfFuel
  | fuel + 1, env, inFn, ls, e =>
  match e with
  | .num b => .ok (.num (F64.ofBits b))
  | .str s => .ok (.str s)
  | .bool b => .ok (.bool b)
  | .none => .ok .none
  | .list items => do .ok (.list (← evalList fuel env inFn ls items))
  | .some e => do .ok (.some (← eval fuel env inFn ls e))
  | .template parts => do
    let ss ← evalDisplays fuel env inFn ls parts
    .ok (.str (String.join ss))
  | .var x =>
    match lookup x ls with
    | .some v => .ok v
    | .none => if inFn then .error (.unbound x) else env.global x
  | .member e f => do
    match ← eval fuel env inFn ls e with
    | .record shape fields =>
      match env.fieldIndex shape f with
      | .some i => (fields[i]?).elim (.error (.type s!"short record `{shape}`")) .ok
      | .none => .error (.type s!"`{shape}` has no field `{f}`")
    | _ => .error (.type "member of a value that is not a record")
  | .call name args =>
    match env.prog.fns.find? (·.name == name) with
    | .some fd => do
      let vs ← evalList fuel env inFn ls args
      let ps := (fd.params.map (·.1)).zip vs
      eval fuel env true ps.reverse fd.body
    | .none =>
      match name, args with
      | "map", [l, .arrow ps body] => do
        let xs ← (← eval fuel env inFn ls l).asList
        let ys ← evalMap fuel env inFn ls ps body xs 0
        .ok (.list ys)
      | "filter", [l, .arrow ps body] => do
        let xs ← (← eval fuel env inFn ls l).asList
        let ys ← evalFilter fuel env inFn ls ps body xs 0
        .ok (.list ys)
      -- LLP 1116.016 §5: each key once, by `map`'s callback, then the sort.
      | "sortBy", l :: .arrow ps body :: dir => do
        let xs ← (← eval fuel env inFn ls l).asList
        let ks ← evalMap fuel env inFn ls ps body xs 0
        let d ← sortDir dir
        sortByKeys xs ks d
      | "pending", [.var x] =>
        -- Answers here are synchronous: a settled resource is never
        -- pending, and an unsettled one is not known yet.
        if env.prog.resources.any (·.name == x) then
          (lookup x env.resources).elim (.error .pending) (fun _ => .ok (.bool false))
        else .ok (.bool false)
      | "failed", [.var x] =>
        -- A source here never fails.
        if env.prog.resources.any (·.name == x) then
          (lookup x env.resources).elim (.error .pending) (fun _ => .ok (.bool false))
        else .ok (.bool false)
      | "failure", [.var x] =>
        -- Nor says why (LLP 1109 D3).
        if env.prog.resources.any (·.name == x) then
          (lookup x env.resources).elim (.error .pending) (fun _ => .ok .none)
        else .ok .none
      | "current", [.var x] =>
        -- Every settled answer here answers its arguments; an idle
        -- resource's value is no answer (LLP 1161.001 D5, 1161.002 D2).
        if env.prog.resources.any (·.name == x) then
          (lookup x env.resources).elim (.error .pending) (fun _ => .ok (.bool !(env.idle.contains x)))
        else .ok (.bool false)
      | _, _ => do
        let vs ← evalList fuel env inFn ls args
        stdlib env name vs
  | .record shape base fields => do
    let b ← match base with
      | .none => pure Option.none
      | .some e => do
        match ← eval fuel env inFn ls e with
        | .record _ fs => pure (Option.some fs)
        | _ => .error (.type "record base that is not a record")
    let decl ← (env.shape shape).elim (.error (.type s!"unknown shape `{shape}`")) .ok
    let vs ← evalFields fuel env inFn ls fields b decl.fields 0
    .ok (.record shape vs)
  | .unary .neg e => do
    match ← eval fuel env inFn ls e with
    | .num x => .ok (.num (-x))
    | _ => .error (.type "negation of a value that is not a number")
  | .unary .not e => do
    match ← eval fuel env inFn ls e with
    | .bool b => .ok (.bool !b)
    | _ => .error (.type "`not` of a value that is not a bool")
  | .binary .and a b => do
    match ← eval fuel env inFn ls a with
    | .bool false => .ok (.bool false)
    | .bool true => eval fuel env inFn ls b
    | _ => .error (.type "`and` of a value that is not a bool")
  | .binary .or a b => do
    match ← eval fuel env inFn ls a with
    | .bool true => .ok (.bool true)
    | .bool false => eval fuel env inFn ls b
    | _ => .error (.type "`or` of a value that is not a bool")
  | .binary op a b => do
    let va ← eval fuel env inFn ls a
    let vb ← eval fuel env inFn ls b
    binop op va vb
  | .ternary c a b => do
    match ← eval fuel env inFn ls c with
    | .bool true => eval fuel env inFn ls a
    | .bool false => eval fuel env inFn ls b
    | _ => .error (.type "condition that is not a bool")
  | .matchOpt s x a b => do
    match ← eval fuel env inFn ls s with
    | .some v => eval fuel env inFn ((x, v) :: ls) a
    | .none => eval fuel env inFn ls b
    | _ => .error (.type "match on a value that is not an option")
  | .arrow _ _ => .error (.type "an arrow outside `map`, `filter` or `sortBy`")
  | .letE x v body => do
    let w ← eval fuel env inFn ls v
    eval fuel env inFn ((x, w) :: ls) body
  | .named _ _ => .error (.type "a named argument outside a record or command")
  | .typed e _ => eval fuel env inFn ls e

def evalList : Nat → Env → Bool → Locals → List Expr → Result (List Value)
  | 0, _, _, _, _ => .error outOfFuel
  | _ + 1, _, _, _, [] => .ok []
  | fuel + 1, env, inFn, ls, e :: es => do
    let v ← eval fuel env inFn ls e
    let vs ← evalList fuel env inFn ls es
    .ok (v :: vs)

def evalDisplays : Nat → Env → Bool → Locals → List Expr → Result (List String)
  | 0, _, _, _, _ => .error outOfFuel
  | _ + 1, _, _, _, [] => .ok []
  | fuel + 1, env, inFn, ls, e :: es => do
    let s ← (← eval fuel env inFn ls e).display
    let ss ← evalDisplays fuel env inFn ls es
    .ok (s :: ss)

def evalMap : Nat → Env → Bool → Locals → List String → Expr → List Value → Nat → Result (List Value)
  | 0, _, _, _, _, _, _, _ => .error outOfFuel
  | _ + 1, _, _, _, _, _, [], _ => .ok []
  | fuel + 1, env, inFn, ls, ps, body, x :: xs, i => do
    let y ← eval fuel env inFn (bindParams ps x i ls) body
    let ys ← evalMap fuel env inFn ls ps body xs (i + 1)
    .ok (y :: ys)

def evalFilter : Nat → Env → Bool → Locals → List String → Expr → List Value → Nat → Result (List Value)
  | 0, _, _, _, _, _, _, _ => .error outOfFuel
  | _ + 1, _, _, _, _, _, [], _ => .ok []
  | fuel + 1, env, inFn, ls, ps, body, x :: xs, i => do
    let keep ← eval fuel env inFn (bindParams ps x i ls) body
    let ys ← evalFilter fuel env inFn ls ps body xs (i + 1)
    match keep with
    | .bool true => .ok (x :: ys)
    | .bool false => .ok ys
    | _ => .error (.type "filter callback that is not a bool")

/-- A record's fields in declaration order: the one written, else the
base's. -/
def evalFields : Nat → Env → Bool → Locals → List (String × Expr) → Option (List Value) →
    List Field → Nat → Result (List Value)
  | 0, _, _, _, _, _, _, _ => .error outOfFuel
  | _ + 1, _, _, _, _, _, [], _ => .ok []
  | fuel + 1, env, inFn, ls, written, base, f :: fs, i => do
    let v ← match lookupField f.name written with
      | .some e => eval fuel env inFn ls e
      | .none =>
        match base with
        | .some bs => (bs[i]?).elim (.error (.type "short record base")) .ok
        | .none => .error (.type s!"record without field `{f.name}`")
    let vs ← evalFields fuel env inFn ls written base fs (i + 1)
    .ok (v :: vs)

end

end Contract
