//! Plan bytecode → JavaScript.
//!
//! The VM (`runner/src/vm.rs`) is a stack machine with forward jumps only, so
//! a body translates one instruction at a time: straight-line code builds
//! expressions on a symbolic stack; at a jump, a label or a side effect the
//! stack is flushed to registers (`s0`, `s1`, …, one per depth), and a
//! forward jump is a `break` out of a labeled block that ends at its target.
//! Locals are `l<index>` (the VM's absolute locals index). A `Map`/`Filter`
//! callback body is its own arrow function over `l<base>`, `l<base+1>`.
//!
//! Values: numbers, strings and bools are JavaScript's; a record or list is
//! an array; `none` is `null` and `some(x)` is `x` (the checker refuses an
//! option directly inside an option, LLP 1090 D2); unit is `null`.
//!
//! The runner's evaluation bounds (LLP 1090 D1, D3) are checked where the VM
//! checks them, in its order: a body with a list step (a `Map`, `Filter`,
//! `join`, or a list builder, LLP 1088 §9.1) is *metered*, its function
//! counting steps in a local `$s` from 0,
//! so each call is one evaluation; a `Map`/`Filter` is a loop that steps and
//! sums its result's extent; a `Record`/`List` is `K`, a `Concat` `cc`, and
//! the roster's string builders take their pc (budget.js).

use exact_plan::{Opcode, Plan, Stdlib};
use exact_runner::vm::{instructions, Instruction};
use std::collections::{BTreeMap, BTreeSet};

/// What names a body may read, from where it is compiled.
#[derive(Clone, Default)]
pub struct Scope {
    /// JavaScript label, evaluated only in the trap catch; whether it poisons a tree update.
    pub evaluation: Option<(String, bool)>,
    /// JavaScript getters for the enclosing region frames, innermost last:
    /// (item, index, bound).
    pub frames: Vec<Frame>,
    /// Arm-owned derives are lexical bindings. Their local names are independent of the plan row.
    pub local_derives: std::rc::Rc<BTreeMap<usize, (String, usize)>>,
    /// Enclosing status-owner elements: node index -> (local element name, scope depth).
    pub status_owners: std::rc::Rc<BTreeMap<u32, (String, usize)>>,
    /// Emit root getters, handlers and literals as operands a shared body can take as arguments.
    pub capture: bool,
    /// Sites after variable-length slot content have no fixed offset from the enclosing mount.
    pub capture_sites: bool,
    /// Whether this is an action body (writes and commands are allowed).
    pub action: bool,
    /// A shared at-read body accepts its reader's budget.
    pub unsettled: bool,
    /// The JavaScript object holding the row slots in force (LLP 1017 P4c:
    /// a slot owned by a `for` lives on its row), by slot index.
    pub rows: Option<String>,
    /// Row slots available in this scope, excluding slots owned by descendants.
    pub row_slots: BTreeSet<usize>,
    /// Enclosing arms whose owned state, resources and mutations live on `rows`.
    pub owned_arms: BTreeSet<u32>,
    /// The JavaScript expression of the instance path in force, where the
    /// plan has a child's resource (LLP 1035.005.004 D8): each region
    /// crossed, with its arm or its row's key.
    pub path: Option<String>,
}

impl Scope {
    pub fn operand(&self, js: String) -> String {
        if self.capture {
            format!("\0v:{js}\0")
        } else {
            js
        }
    }

    pub(crate) fn row_member(&self, rows: &str, name: String) -> String {
        if self.capture {
            format!(
                "{rows}[{}]",
                self.operand(serde_json::to_string(&name).unwrap())
            )
        } else {
            format!("{rows}.{name}")
        }
    }

    pub fn derive(&self, i: usize) -> String {
        match self.local_derives.get(&i) {
            Some((name, depth)) if self.capture && *depth > 0 => binder_ref(*depth, "d_L", name),
            Some((name, _)) => name.clone(),
            None => self.operand(format!("d_{i}")),
        }
    }

    pub(crate) fn frame_binding(&self, name: &str, depth: usize) -> String {
        if self.capture && depth > 0 {
            binder_ref(depth, name, "")
        } else {
            name.to_string()
        }
    }

    pub(crate) fn status_owner(&self, node: u32) -> String {
        match self.status_owners.get(&node) {
            Some((name, depth)) if self.capture && *depth > 0 => lexical_operand(name, *depth),
            Some((name, _)) => name.clone(),
            None => format!("e{node}"),
        }
    }
}

/// A nested mount may take this binding as an argument up to its declaring scope.
pub(crate) fn lexical_operand(name: &str, depth: usize) -> String {
    format!("\0l{depth}:{name}\0")
}

/// A depth-indexed lexical binder declared at `depth` (`templates.rs` normalizes
/// declarations inside a shared mount to relative depths and shifts inlined copies).
pub(crate) fn binder_decl(depth: usize, prefix: &str, suffix: &str) -> String {
    format!("\0D{depth}:{prefix}:{suffix}\0")
}

/// A reference to a depth-indexed lexical binder declared at `depth`.
pub(crate) fn binder_ref(depth: usize, prefix: &str, suffix: &str) -> String {
    format!("\0R{depth}:{prefix}:{suffix}\0")
}

/// Signals and settled derives ignore arguments. An at-read derive charges
/// its caller's budget and reports the instruction that read it.
pub(crate) fn getter_args(capture: bool, shared: bool, pc: Option<&str>) -> String {
    if capture {
        let op = if shared { 'b' } else { 'g' };
        format!("\0{op}:{}\0", pc.unwrap_or(""))
    } else if let Some(pc) = pc {
        let budget = if shared { "$budget" } else { "undefined" };
        format!("({budget},{pc})")
    } else {
        "()".into()
    }
}

/// One region frame's getters.
#[derive(Clone, Default)]
pub struct Frame {
    pub item: Option<String>,
    pub index: Option<String>,
    pub bound: Option<String>,
    /// Lexical scope depth declaring this frame's bindings (`templates.rs`), or 0 when local.
    pub depth: usize,
}

/// Runtime names the generated code uses (for the import lists).
#[derive(Default)]
pub struct Uses {
    /// Resource fields read as Markdown, also prepared before an unopened view mounts.
    pub markdown_paths: BTreeSet<Vec<usize>>,
    pub names: BTreeSet<String>,
    /// The host commands the plan's actions name (LLP 1047.002 D1): the ones
    /// commands.js exports are imported from it by name and handed to the
    /// runtime, so a command no action names is never linked.
    pub commands: BTreeSet<String>,
    /// budget.js's (LLP 1090 D3).
    pub budget: BTreeSet<String>,
    /// How many times generated code named one of budget.js's: a body
    /// that named none cannot trap.
    pub metered: usize,
    /// Module-scope constants, by name: JavaScript built once from the plan
    /// that many sites share (LLP 1071 §7, generated code at scale).
    pub consts: BTreeMap<String, String>,
    /// The constants `share` made, by value.
    pub shared: BTreeMap<String, String>,
}

impl Uses {
    pub fn rt(&mut self, name: &str) -> String {
        self.names.insert(name.to_string());
        name.to_string()
    }

    pub fn budget(&mut self, name: &str) -> String {
        self.metered += 1;
        self.budget.insert(name.to_string());
        name.to_string()
    }

    /// `name`, a module-scope constant of `value`'s JavaScript (built once).
    pub fn constant(&mut self, name: &str, value: impl FnOnce() -> String) -> String {
        self.consts.entry(name.to_string()).or_insert_with(value);
        name.to_string()
    }

    /// `value`'s JavaScript as a module-scope constant, one per distinct
    /// value (`$$<kind><n>`, a name no other generated code takes).
    pub fn share(&mut self, kind: char, value: String) -> String {
        if let Some(name) = self.shared.get(&value) {
            return name.clone();
        }
        let name = format!("$${kind}{}", self.shared.len());
        self.consts.insert(name.clone(), value.clone());
        self.shared.insert(value, name.clone());
        name
    }
}

/// The roster entries that build a string past `MAX_STRING`'s reach, and
/// `sortBy`'s list: budget.js checks their result at the call's pc.
fn checked(f: Stdlib) -> bool {
    matches!(
        f,
        Stdlib::Join
            | Stdlib::SortBy
            | Stdlib::T
            | Stdlib::EncodeURIComponent
            | Stdlib::EncodeRouteSegment
            | Stdlib::EscapeHtml
            | Stdlib::ReplaceAll
            | Stdlib::ToLowerCase
            | Stdlib::ToUpperCase
    )
}

/// The roster entries that take list steps on the caller's budget: `join`,
/// and the list builders (LLP 1088 §9.1), which take its `$s` and leave
/// their own steps in budget.js's `ST`.
fn stepped(f: u64) -> bool {
    [
        Stdlib::Join,
        Stdlib::Concat,
        Stdlib::Slice,
        Stdlib::Includes,
        Stdlib::IndexOf,
        Stdlib::Split,
        Stdlib::Sum,
        Stdlib::Range,
        Stdlib::Flat,
    ]
    .iter()
    .any(|&g| f == g as u64)
}

/// Whether `ins` takes list steps, so its function counts them (D1).
fn metered(ins: &[Instruction]) -> bool {
    ins.iter().any(|i| {
        matches!(i.op, Opcode::Map | Opcode::Filter) || i.op == Opcode::Call && stepped(i.args[0])
    })
}

/// Whether `code` reads or writes a row slot.
pub fn touches_rows(plan: &Plan, code: &[u8]) -> bool {
    exact_runner::vm::transitive_instructions(plan, code)
        .flatten()
        .any(|i| {
            matches!(i.op, Opcode::LoadSlot | Opcode::StoreSlot)
                && plan.slots[i.args[0] as usize].owner.is_some()
                || reads_resource(i.op) && plan.resources[i.args[0] as usize].owner.is_some()
                || reads_mutation(i.op) && plan.mutations[i.args[0] as usize].owner.is_some()
        })
}

/// Whether `op` sends to or reads mutation `args[0]`.
fn reads_mutation(op: Opcode) -> bool {
    matches!(
        op,
        Opcode::Send | Opcode::PendingMutation | Opcode::FailedMutation | Opcode::FailureMutation
    )
}

/// Whether `op` reads or refreshes resource `args[0]`.
fn reads_resource(op: Opcode) -> bool {
    matches!(
        op,
        Opcode::LoadResource
            | Opcode::Refresh
            | Opcode::PendingResource
            | Opcode::CurrentResource
            | Opcode::FailedResource
            | Opcode::FailureResource
    )
}

/// A JavaScript function expression for `code` (`() => …`, or `(p0, …) =>`
/// with `params` parameters).
pub fn function(
    plan: &Plan,
    code: &[u8],
    scope: &Scope,
    params: usize,
    uses: &mut Uses,
) -> Result<String, String> {
    let ins: Vec<Instruction> = instructions(code)
        .collect::<Result<_, _>>()
        .map_err(|t| format!("malformed code: {t:?}"))?;
    let before = uses.metered;
    let loads = ins
        .iter()
        .filter(|i| i.op == Opcode::LoadDerive && plan.unsettled_body(i.args[0] as u32).is_some())
        .count();
    let shared = scope.unsettled || loads > 1 || loads != 0 && metered(&ins);
    let mut t = Translator {
        shared,
        plan,
        scope,
        uses,
        out: String::new(),
        stack: Vec::new(),
        max_depth: 0,
        locals: 0,
        max_local: None,
        base_local: 0,
    };
    let body = t.range(&ins, 0, ins.len())?;
    let ps: Vec<String> = (0..params).map(|i| format!("p{i}")).collect();
    let head = format!("({})", ps.join(","));
    if shared || metered(&ins) {
        let out = t.out.strip_suffix("return;").unwrap_or(&t.out);
        let ret = match body {
            Body::Expr(e) => format!("return {e};"),
            Body::Stmts => String::new(),
        };
        let (head, init) = if scope.unsettled {
            ("($budget)".to_string(), "")
        } else if shared {
            (head, "let $budget={s:0,n:0,d:0};")
        } else {
            (head, "let $s=0;")
        };
        let f = format!("{head}=>{{{init}{}{out}{ret}}}", t.decls());
        return Ok(evaluated(f, scope, before, uses));
    }
    let f = wrap(&head, &t, body);
    Ok(evaluated(f, scope, before, uses))
}

/// `code` as one JavaScript expression evaluated where it is written: the
/// expression itself for straight-line code, else an immediately called
/// function.
pub fn expression(
    plan: &Plan,
    code: &[u8],
    scope: &Scope,
    uses: &mut Uses,
) -> Result<String, String> {
    let f = function(plan, code, scope, 0, uses)?;
    Ok(called_expression(f))
}

pub fn called_expression(f: String) -> String {
    match f.strip_prefix("()=>") {
        Some(e) if !e.starts_with('{') => e.to_string(),
        _ => format!("({f})()"),
    }
}

pub fn evaluated(f: String, scope: &Scope, before: usize, uses: &mut Uses) -> String {
    let Some((label, instance)) = &scope.evaluation else {
        return f;
    };
    if uses.metered == before {
        return f;
    }
    let guard = uses.budget("$E");
    let (head, body) = f.split_once("=>").expect("function");
    let body = if body.starts_with('{') {
        body[1..body.len() - 1].to_string()
    } else {
        format!("return {body};")
    };
    format!(
        "{head}=>{{try{{{body}}}catch($e){{{guard}($e,{label},{});}}}}",
        *instance as u8
    )
}

/// A scope whose label is only constructed if this evaluation traps.
pub fn evaluation(scope: &Scope, label: String, instance: bool) -> Scope {
    Scope {
        evaluation: Some((
            scope.operand(serde_json::to_string(&label).unwrap()),
            instance,
        )),
        ..scope.clone()
    }
}

fn wrap(head: &str, t: &Translator<'_>, body: Body) -> String {
    match body {
        Body::Expr(e) if t.out.is_empty() => format!("{head}=>{}", paren_object(&e)),
        _ => {
            let out = t.out.strip_suffix("return;").unwrap_or(&t.out);
            format!("{head}=>{{{}{out}}}", t.decls())
        }
    }
}

fn paren_object(e: &str) -> String {
    if e.starts_with('{') {
        format!("({e})")
    } else {
        e.to_string()
    }
}

enum Body {
    /// Straight-line code whose whole result is one expression.
    Expr(String),
    /// Statements were written to `out` (ending in a return or not).
    Stmts,
}

struct Translator<'a> {
    shared: bool,
    plan: &'a Plan,
    scope: &'a Scope,
    uses: &'a mut Uses,
    out: String,
    stack: Vec<String>,
    max_depth: usize,
    locals: u16,
    max_local: Option<u16>,
    base_local: u16,
}

fn reg(d: usize) -> String {
    format!("s{d}")
}

impl Translator<'_> {
    fn decls(&self) -> String {
        let used = |r: &String| self.out.contains(&format!("{r}="));
        let mut names: Vec<String> = (0..self.max_depth).map(reg).filter(used).collect();
        if let Some(m) = self.max_local {
            names.extend((self.base_local..=m).map(|k| format!("l{k}")));
        }
        if names.is_empty() {
            String::new()
        } else {
            format!("let {};", names.join(","))
        }
    }

    /// Resource `i`'s reader: the root's `r_<i>`, or a child's on the
    /// instance in force (LLP 1035.005.004 D1).
    fn resource(&self, i: u64) -> Result<String, String> {
        if self.plan.resources[i as usize].owner.is_none() {
            return Ok(self.scope.operand(format!("r_{i}")));
        }
        let rows = (self.scope.rows.as_ref())
            .ok_or("a child's resource read with no instance in force")?;
        Ok(self.scope.row_member(rows, format!("r{i}")))
    }

    /// Mutation `i`'s object: the root's `m_<i>`, or a child's, the
    /// instance's in force (LLP 1035.005.004 D6).
    fn mutation(&self, i: u64) -> Result<String, String> {
        if self.plan.mutations[i as usize].owner.is_none() {
            return Ok(self.scope.operand(format!("m_{i}")));
        }
        let rows = (self.scope.rows.as_ref())
            .ok_or("a child's mutation used with no instance in force")?;
        Ok(self.scope.row_member(rows, format!("m{i}")))
    }

    fn push(&mut self, e: String) {
        self.stack.push(e);
        self.max_depth = self.max_depth.max(self.stack.len());
    }

    fn pop(&mut self) -> Result<String, String> {
        self.stack
            .pop()
            .ok_or_else(|| "stack underflow".to_string())
    }

    fn popn(&mut self, n: usize) -> Result<Vec<String>, String> {
        if self.stack.len() < n {
            return Err("stack underflow".into());
        }
        Ok(self.stack.split_off(self.stack.len() - n))
    }

    /// Materialize every symbolic entry into its register.
    fn flush(&mut self) {
        for (d, e) in self.stack.iter_mut().enumerate() {
            let r = reg(d);
            if *e != r {
                self.out.push_str(&format!("{r}={e};"));
                *e = r;
            }
        }
    }

    fn registers(&mut self, depth: usize) {
        self.stack = (0..depth).map(reg).collect();
        self.max_depth = self.max_depth.max(depth);
    }

    fn range(&mut self, ins: &[Instruction], from: usize, to: usize) -> Result<Body, String> {
        let end_pc = ins.get(to).map(|i| i.pc).unwrap_or(usize::MAX);
        // Top-level jumps of this range (callback bodies are their own).
        let mut targets: Vec<(usize, usize)> = Vec::new(); // (start pc, target pc)
        let mut i = from;
        while i < to {
            let x = &ins[i];
            match x.op {
                Opcode::Jump | Opcode::JumpIfFalse | Opcode::JumpIfNone => {
                    let target = x.args[0] as usize;
                    match targets.iter_mut().find(|(_, t)| *t == target) {
                        Some(e) => e.0 = e.0.min(x.pc),
                        None => targets.push((x.pc, target)),
                    }
                }
                Opcode::Map | Opcode::Filter => {
                    let end = x.args[0] as usize;
                    while i + 1 < to && ins[i + 1].pc < end {
                        i += 1;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        // Laminar: a block that starts inside another and ends after it
        // opens where the other opens instead.
        loop {
            let mut changed = false;
            for a in 0..targets.len() {
                for b in 0..targets.len() {
                    let (sa, ta) = targets[a];
                    let (sb, tb) = targets[b];
                    if sa < sb && sb < ta && ta < tb {
                        targets[b].0 = sa;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        let label = |t: usize| format!("L{t}");
        let mut depth_at: Vec<(usize, usize, u16)> = Vec::new(); // target, depth, locals
        let mut dead = false;
        let mut i = from;
        while i < to {
            let x = ins[i];
            // Close blocks ending here, then open blocks starting here.
            let closing: Vec<usize> = targets
                .iter()
                .filter(|(_, t)| *t == x.pc)
                .map(|(_, t)| *t)
                .collect();
            if !closing.is_empty() {
                let recorded = depth_at.iter().find(|(t, _, _)| *t == x.pc).copied();
                if dead {
                    let (_, d, l) = recorded.ok_or("unreached label")?;
                    self.registers(d);
                    self.locals = l;
                } else {
                    self.flush();
                }
                for _ in &closing {
                    self.out.push('}');
                }
                dead = false;
            }
            let mut opening: Vec<(usize, usize)> = targets
                .iter()
                .filter(|(s, _)| *s == x.pc)
                .copied()
                .collect();
            opening.sort_by_key(|e| std::cmp::Reverse(e.1));
            for (_, t) in &opening {
                self.out.push_str(&format!("{}:{{", label(*t)));
            }
            if dead {
                return Err(format!("unreachable code at pc {}", x.pc));
            }
            let mut record = |me: &mut Self, target: usize| {
                depth_at.push((target, me.stack.len(), me.locals));
            };
            match x.op {
                Opcode::Number => self.push(self.scope.operand(number(x.number))),
                Opcode::Bool => self.push(
                    self.scope
                        .operand(if x.args[0] != 0 { "!0" } else { "!1" }.into()),
                ),
                Opcode::Str => {
                    let s = self.plan.str(exact_plan::StrId(x.args[0] as u32));
                    let s = serde_json::to_string(s).unwrap();
                    // A long one (an icon's path) once, however many sites read it.
                    let s = if s.len() >= LONG_STRING {
                        self.uses.share('s', s)
                    } else {
                        s
                    };
                    self.push(self.scope.operand(s))
                }
                Opcode::None | Opcode::Unit => self.push("null".into()),
                Opcode::Some | Opcode::Unwrap => {}
                Opcode::LoadSlot => {
                    let slot = &self.plan.slots[x.args[0] as usize];
                    let getter = if slot.owner.is_some() {
                        let rows = self
                            .scope
                            .rows
                            .clone()
                            .ok_or("a row slot read with no row in force")?;
                        format!("{rows}[{}]", self.scope.operand(x.args[0].to_string()))
                    } else {
                        self.scope.operand(format!("s_{}", x.args[0]))
                    };
                    let args = getter_args(self.scope.capture, self.shared, None);
                    self.push(format!("{getter}{args}"))
                }
                Opcode::LoadDerive => {
                    let pc = if self.plan.unsettled_body(x.args[0] as u32).is_some() {
                        self.uses.budget("$atRead");
                        Some(x.pc.to_string())
                    } else {
                        None
                    };
                    let args = getter_args(self.scope.capture, self.shared, pc.as_deref());
                    self.push(format!("{}{args}", self.scope.derive(x.args[0] as usize)));
                }
                Opcode::LoadResource => {
                    let r = self.resource(x.args[0])?;
                    self.push(format!("{r}()"))
                }
                Opcode::LoadParam => self.push(format!("p{}", x.args[0])),
                Opcode::LoadItem | Opcode::LoadIndex | Opcode::LoadBound => {
                    let d = x.args[0] as usize;
                    let f = self
                        .scope
                        .frames
                        .len()
                        .checked_sub(d + 1)
                        .and_then(|i| self.scope.frames.get(i))
                        .ok_or("a frame read outside its region")?;
                    let g = match x.op {
                        Opcode::LoadItem => &f.item,
                        Opcode::LoadIndex => &f.index,
                        _ => &f.bound,
                    }
                    .as_deref()
                    .ok_or("a frame read the frame does not hold")?;
                    let g = self.scope.frame_binding(g, f.depth);
                    self.push(format!("{g}()"))
                }
                Opcode::Field => {
                    let e = self.pop()?;
                    self.push(format!("{e}[{}]", x.args[0]))
                }
                Opcode::Record => {
                    let n = self.plan.types[x.args[0] as usize].fields.len as usize;
                    let f = self.popn(n)?;
                    let k = self.uses.budget("K");
                    self.push(format!("{k}([{}],{})", f.join(","), x.pc))
                }
                Opcode::List => {
                    let f = self.popn(x.args[0] as usize)?;
                    let k = self.uses.budget("K");
                    self.push(format!("{k}([{}],{})", f.join(","), x.pc))
                }
                Opcode::Add => self.bin("+")?,
                Opcode::Concat => {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    let cc = self.uses.budget("cc");
                    self.push(format!("{cc}({a},{b},{})", x.pc))
                }
                Opcode::Sub => self.bin("-")?,
                Opcode::Mul => self.bin("*")?,
                Opcode::Div => self.bin("/")?,
                Opcode::Rem => self.bin("%")?,
                Opcode::Lt => self.bin("<")?,
                Opcode::Le => self.bin("<=")?,
                Opcode::Gt => self.bin(">")?,
                Opcode::Ge => self.bin(">=")?,
                Opcode::Eq | Opcode::Ne => {
                    let b = self.pop()?;
                    let a = self.pop()?;
                    let not = x.op == Opcode::Ne;
                    if primitive(&a) || primitive(&b) {
                        self.push(format!("({a}{}{b})", if not { "!==" } else { "===" }))
                    } else {
                        let eq = self.uses.rt("equal");
                        self.push(format!("{}{eq}({a},{b})", if not { "!" } else { "" }))
                    }
                }
                Opcode::Not => {
                    let a = self.pop()?;
                    self.push(format!("!{a}"))
                }
                Opcode::Neg => {
                    let a = self.pop()?;
                    self.push(format!("(-{a})"))
                }
                Opcode::Call => {
                    let f = Stdlib::from_wire(x.args[0] as u8).ok_or("unknown stdlib entry")?;
                    let mut args = self.popn(f.arity())?;
                    if f == Stdlib::Join {
                        // Its steps, taken before it joins (vm.rs): the list's
                        // length on this evaluation's `$s`.
                        self.flush();
                        let d = self.stack.len();
                        let (list, sep) = (reg(d), reg(d + 1));
                        self.max_depth = self.max_depth.max(d + 2);
                        let (t, join) = (self.uses.budget("$T"), self.uses.budget("x_join"));
                        for (r, e) in [(&list, &args[0]), (&sep, &args[1])] {
                            if r != e {
                                self.out.push_str(&format!("{r}={e};"));
                            }
                        }
                        self.out.push_str(&format!(
                            "if(({steps}+={list}.length)>65536){t}(\"IterationLimit\",{pc});{list}={join}({list},{sep},{pc});",
                            pc = x.pc,
                            steps = if self.shared { "$budget.s" } else { "$s" }
                        ));
                        self.push(list);
                    } else if stepped(f as u64) {
                        // `concat`, `slice`, `includes` (LLP 1088 §9.1): this
                        // evaluation's `$s` in, their steps out, at the VM's
                        // point in its order.
                        self.flush();
                        let d = self.stack.len();
                        let regs: Vec<String> = (0..args.len()).map(|k| reg(d + k)).collect();
                        self.max_depth = self.max_depth.max(d + args.len());
                        for (r, e) in regs.iter().zip(&args) {
                            if r != e {
                                self.out.push_str(&format!("{r}={e};"));
                            }
                        }
                        let (st, name) = (
                            self.uses.budget("ST"),
                            self.uses.budget(&format!("x_{}", f.name())),
                        );
                        self.out.push_str(&format!(
                            "{r}={name}({},{steps},{pc});{steps}+={st};",
                            regs.join(","),
                            r = regs[0],
                            pc = x.pc,
                            steps = if self.shared { "$budget.s" } else { "$s" }
                        ));
                        self.push(regs[0].clone());
                    } else if checked(f) {
                        args.push(x.pc.to_string());
                        let name = self.uses.budget(&format!("x_{}", f.name()));
                        self.push(format!("{name}({})", args.join(",")))
                    } else {
                        let name = self.uses.rt(&format!("x_{}", f.name()));
                        self.push(format!("{name}({})", args.join(",")))
                    }
                }
                Opcode::Jump => {
                    self.flush();
                    record(self, x.args[0] as usize);
                    self.out
                        .push_str(&format!("break {};", label(x.args[0] as usize)));
                    dead = true;
                }
                Opcode::JumpIfFalse => {
                    let c = self.pop()?;
                    self.flush();
                    record(self, x.args[0] as usize);
                    self.out
                        .push_str(&format!("if(!{c})break {};", label(x.args[0] as usize)));
                }
                Opcode::JumpIfNone => {
                    self.flush();
                    record(self, x.args[0] as usize);
                    let top = self.stack.last().ok_or("stack underflow")?.clone();
                    self.out.push_str(&format!(
                        "if({top}==null)break {};",
                        label(x.args[0] as usize)
                    ));
                }
                Opcode::Pop => {
                    self.pop()?;
                }
                Opcode::BindLocal => {
                    let v = self.pop()?;
                    self.flush();
                    let k = self.locals;
                    self.locals += 1;
                    self.max_local = Some(self.max_local.map_or(k, |m| m.max(k)));
                    self.out.push_str(&format!("l{k}={v};"));
                }
                Opcode::LoadLocal => self.push(format!("l{}", x.args[0])),
                Opcode::DropLocal => self.locals = self.locals.saturating_sub(1),
                Opcode::Map | Opcode::Filter => {
                    let end = x.args[0] as usize;
                    let list = self.pop()?;
                    let mut j = i + 1;
                    while j < to && ins[j].pc < end {
                        j += 1;
                    }
                    let base = self.locals;
                    let mut inner = Translator {
                        shared: self.shared,
                        plan: self.plan,
                        scope: self.scope,
                        uses: self.uses,
                        out: String::new(),
                        stack: Vec::new(),
                        max_depth: 0,
                        locals: base + 2,
                        max_local: None,
                        base_local: base + 2,
                    };
                    let body = inner.range(ins, i + 1, j)?;
                    let body = match body {
                        Body::Expr(e) if inner.out.is_empty() => paren_object(&e),
                        Body::Expr(e) => {
                            inner.out.push_str(&format!("return {e};"));
                            format!("{{{}{}}}", inner.decls(), inner.out)
                        }
                        Body::Stmts => format!("{{{}{}}}", inner.decls(), inner.out),
                    };
                    let f = format!("(l{base},l{})=>{body}", base + 1);
                    let looped = self.looped(x.op == Opcode::Map, &list, &f, x.pc);
                    self.push(looped);
                    i = j;
                    continue;
                }
                Opcode::StoreSlot => {
                    if !self.scope.action {
                        return Err("a write outside an action".into());
                    }
                    let v = self.pop()?;
                    self.flush();
                    let w = self.uses.rt("W");
                    let target = if self.plan.slots[x.args[0] as usize].owner.is_some() {
                        let rows = self
                            .scope
                            .rows
                            .clone()
                            .ok_or("a row slot write with no row in force")?;
                        format!("{rows}[{}]", self.scope.operand(x.args[0].to_string()))
                    } else {
                        self.scope.operand(format!("s_{}", x.args[0]))
                    };
                    self.out.push_str(&format!("{w}({target},{v});"));
                }
                Opcode::Command => {
                    if !self.scope.action {
                        return Err("a command outside an action".into());
                    }
                    let name = self
                        .plan
                        .str(exact_plan::StrId(x.args[0] as u32))
                        .to_string();
                    let args = self.popn(x.args[1] as usize)?;
                    self.flush();
                    // The app's chosen language lands with the action's
                    // writes (chosen.js, imported by a plan that runs it).
                    if name == "setLocale" {
                        self.out
                            .push_str(&format!("$setLocale({});", args.join(",")));
                    } else {
                        self.uses.commands.insert(name.clone());
                        let c = self.uses.rt("C");
                        self.out.push_str(&format!(
                            "{c}({},[{}]);",
                            serde_json::to_string(&name).unwrap(),
                            args.join(",")
                        ));
                    }
                }
                Opcode::Refresh => {
                    self.flush();
                    let refresh = self.uses.rt("R");
                    let r = self.resource(x.args[0])?;
                    self.out.push_str(&format!("{refresh}({r});"));
                }
                Opcode::PendingResource => {
                    let r = self.resource(x.args[0])?;
                    self.push(format!("{r}.p()"))
                }
                Opcode::CurrentResource => {
                    let r = self.resource(x.args[0])?;
                    self.push(format!("{r}.c()"))
                }
                Opcode::FailedMutation => {
                    let m = self.mutation(x.args[0])?;
                    self.push(format!("{m}.f()"))
                }
                Opcode::FailureMutation => {
                    let m = self.mutation(x.args[0])?;
                    self.push(format!("{m}.e()"))
                }
                Opcode::FailedResource => {
                    let r = self.resource(x.args[0])?;
                    self.push(format!("{r}.f()"))
                }
                // `none` or the `Failure` record, `[code, message, reason]` (LLP 1109 D3).
                Opcode::FailureResource => {
                    let r = self.resource(x.args[0])?;
                    self.push(format!("{r}.e()"))
                }
                Opcode::Return => {
                    match self.stack.pop() {
                        Some(e) => {
                            // Statements already written (writes, commands) run first.
                            if self.out.is_empty() && i + 1 == to {
                                return Ok(Body::Expr(e));
                            }
                            self.out.push_str(&format!("return {e};"));
                        }
                        None => self.out.push_str("return;"),
                    }
                    dead = true;
                }
                Opcode::Send => {
                    if !self.scope.action {
                        return Err("a send outside an action".into());
                    }
                    let source = self
                        .plan
                        .str(exact_plan::StrId(x.args[1] as u32))
                        .to_string();
                    let args = self.popn(x.args[2] as usize)?;
                    self.flush();
                    let target = self.mutation(x.args[0])?;
                    let m = self.uses.rt("M");
                    self.out.push_str(&format!(
                        "{m}({target},{},[{}]);",
                        serde_json::to_string(&source).unwrap(),
                        args.join(",")
                    ));
                }
                Opcode::PendingMutation => {
                    let m = self.mutation(x.args[0])?;
                    self.push(format!("{m}.p()"))
                }
                // A native module's props (LLP 1024 D1): the pairs as one
                // JSON object of strings, as `stdlib::native_props` writes it.
                Opcode::NativeProps => {
                    let f = self.popn(x.args[0] as usize * 2)?;
                    let np = self.uses.budget("NP");
                    self.push(format!("{np}([{}],{})", f.join(","), x.pc))
                }
            }
            i += 1;
        }
        // A callback body ends at its `end`: its value is the stack's top.
        if end_pc != usize::MAX || to == ins.len() {
            // Close blocks that end exactly at the range's end.
            let closing = targets.iter().filter(|(_, t)| *t == end_pc).count();
            if closing > 0 {
                if dead {
                    let (_, d, l) = depth_at
                        .iter()
                        .find(|(t, _, _)| *t == end_pc)
                        .copied()
                        .ok_or("unreached label")?;
                    self.registers(d);
                    self.locals = l;
                } else {
                    self.flush();
                }
                for _ in 0..closing {
                    self.out.push('}');
                }
                dead = false;
            }
        }
        if dead {
            return Ok(Body::Stmts);
        }
        match self.stack.pop() {
            Some(e) if self.out.is_empty() => Ok(Body::Expr(e)),
            Some(e) => {
                self.out.push_str(&format!("return {e};"));
                Ok(Body::Stmts)
            }
            None => Ok(Body::Stmts),
        }
    }

    /// A `Map` or `Filter` at `pc` over `list`, its body `f`, as the VM runs
    /// one (D3): an empty list is itself and takes no step; each item takes a
    /// step, then runs the body, then adds what it keeps to the result's
    /// extent, trapping where the VM does. A filter that keeps every item is
    /// its list. What came before is flushed first, so it runs first; the
    /// result is the register at this depth.
    fn looped(&mut self, map: bool, list: &str, f: &str, pc: usize) -> String {
        self.flush();
        let r = reg(self.stack.len());
        self.max_depth = self.max_depth.max(self.stack.len() + 1);
        let t = self.uses.budget("$T");
        let (p, q, eb, u) = (
            self.uses.budget("$p"),
            self.uses.budget("$x"),
            self.uses.budget("EB"),
            self.uses.budget("utf8"),
        );
        // `$c` values and `$b` bytes so far, `$e` once those bytes are exact
        // (then a part counts its own exactly); a scalar part inline.
        let kept = if map { "$k+1" } else { "$o.length" };
        let add = format!(
            "if(typeof $v===\"string\"){{$c++;$b+=$e?{u}($v):3*$v.length}}else if(typeof $v===\"object\"&&$v!==null){{$c+={p}($v,$e);$b+={eb}}}else $c++;if($c>16777216||$b>67108864&&($e||($e=1,$b={q}($o,{kept}))>67108864)){t}(\"ValueTooLarge\",{pc})"
        );
        let steps = if self.shared { "$budget.s" } else { "$s" };
        let step = format!("if(++{steps}>65536){t}(\"IterationLimit\",{pc});");
        let each = if map {
            format!("const $v=$f($a[$k],$k);$o[$k]=$v;{add}")
        } else {
            format!("if($f($a[$k],$k)){{const $v=$a[$k];$o.push($v);{add}}}")
        };
        let out = if map { "new Array($n)" } else { "[]" };
        // The result's extent is remembered, as the runner's `remember`.
        let m = self.uses.budget("$m");
        let done = if map {
            format!("{r}={m}($o,$c,$b,$e)")
        } else {
            format!("if($o.length<$n){r}={m}($o,$c,$b,$e)")
        };
        self.out.push_str(&format!(
            "{{const $a={list},$f={f},$n=$a.length;{r}=$a;if($n){{const $o={out};let $c=1,$b=0,$e=0;for(let $k=0;$k<$n;$k++){{{step}{each}}}{done}}}}}"
        ));
        r
    }

    fn bin(&mut self, op: &str) -> Result<(), String> {
        let b = self.pop()?;
        let a = self.pop()?;
        self.push(format!("({a}{op}{b})"));
        Ok(())
    }
}

/// A string literal's length (quoted) from which a module constant holds it.
const LONG_STRING: usize = 64;

/// A number as a JavaScript literal.
pub fn number(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.is_infinite() {
        if n > 0.0 { "Infinity" } else { "(-Infinity)" }.into()
    } else if n == 0.0 && n.is_sign_negative() {
        "(-0)".into()
    } else if n < 0.0 {
        format!("({n})")
    } else {
        format!("{n}")
    }
}

/// Whether a translated expression is a primitive literal, so `===` is the
/// VM's equality for it.
fn primitive(e: &str) -> bool {
    let e = e
        .strip_prefix("\0v:")
        .and_then(|operand| operand.strip_suffix('\0'))
        .filter(|operand| !operand.contains('\0'))
        .unwrap_or(e);
    e.starts_with('"')
        || e.starts_with("$$s")
        || e == "!0"
        || e == "!1"
        || e.parse::<f64>().is_ok()
        || e.starts_with("(-") && e[2..].trim_end_matches(')').parse::<f64>().is_ok()
}

#[cfg(test)]
mod tests {
    use exact_plan::Stdlib;

    /// Every roster entry an `Opcode::Call` can name has its `x_` export in
    /// rt.js (or a runtime file it re-exports: clock.js, pieces.js, roster.js
    /// and router.js; or budget.js, the checked string builders); `at`,
    /// `formatDate` and `formatNumber` compiled and then failed
    /// the bundle for want of one (an app's diary, 2026-10-04). `map` and
    /// `filter` are opcodes with a callback body, never a call.
    #[test]
    fn every_called_roster_entry_has_a_runtime_export() {
        let rt = [
            include_str!("../rt.js"),
            include_str!("../clock.js"),
            include_str!("../pieces.js"),
            include_str!("../roster.js"),
            include_str!("../router.js"),
            include_str!("../format.js"),
            include_str!("../budget.js"),
        ]
        .concat();
        let exported = |name: &str| {
            rt.match_indices(name).any(|(at, _)| {
                !rt[at + name.len()..]
                    .starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$')
            })
        };
        let missing: Vec<&str> = Stdlib::ALL
            .iter()
            .map(|f| f.name())
            .filter(|name| !matches!(*name, "map" | "filter"))
            .filter(|name| !exported(&format!("x_{name}")))
            .collect();
        assert!(missing.is_empty(), "rt.js lacks x_ exports for {missing:?}");
    }
}
