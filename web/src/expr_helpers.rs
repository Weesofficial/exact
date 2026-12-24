//! JavaScript helpers selected by the expressions that reach them.
use super::{function, Checked, Disposition, Plan, Stdlib, Value};

macro_rules! range_source {
    ($args:literal, $limit:literal, $body:literal) => {
        concat!(
            "const $range=",
            $args,
            "=>{if(!(n>=0&&n%1===0))throw Error('RangeCount');",
            $limit,
            $body,
            "};",
        )
    };
    ($mapped:expr, $limit:literal) => {
        if $mapped {
            range_source!(
                "(n,f=i=>i)",
                $limit,
                "const a=Array(n);for(let i=0;i<n;i++)a[i]=f(i,i);return a"
            )
        } else {
            range_source!("n", $limit, "return Array.from({length:n},(_,i)=>i)")
        }
    };
}

fn range_source(mapped: bool, limited: bool) -> &'static str {
    if limited {
        range_source!(mapped, "if(n>$rangeLimit)throw Error('IterationLimit');")
    } else {
        range_source!(mapped, "")
    }
}

// Ordinary lists start at depth zero. A page joins an existing list one level down.
macro_rules! measure_value {
    () => {
        concat!(
            "function measure(v,depth){if(depth>maxDepth)throw Error('ValueTooDeep');",
            "if(++nodes>maxNodes)throw Error('ValueTooLarge');",
            "if(Array.isArray(v)){for(const part of v)measure(part,depth+1);return}",
            "if(typeof v!=='string')return;if(bytes+v.length>maxBytes)throw Error('ValueTooLarge');",
            "if(/^[\\x00-\\x7f]*$/.test(v))bytes+=v.length;",
            "else for(const c of v){const n=c.codePointAt(0);bytes+=n<128?1:n<2048?2:n<65536?3:4;",
            "if(bytes>maxBytes)throw Error('ValueTooLarge')}}"
        )
    };
}

// Declaration order is also the order of definitions in the published script.
macro_rules! helpers {
    ($($name:ident => $source:expr,)+) => {
        #[derive(Clone, Copy)]
        pub(crate) enum Helper {
            $($name,)+
        }

        impl Helper {
            pub(crate) const ALL: &'static [Self] = &[$(Self::$name,)+];

            pub(crate) fn source(self) -> &'static str {
                match self {
                    $(Self::$name => $source,)+
                }
            }
        }
    };
}

helpers! {
    Equal => "const equal=(a,b)=>a===b||(Array.isArray(a)&&Array.isArray(b)&&a.length===b.length&&a.every((v,i)=>equal(v,b[i])));",
    Slice => "const $slice=(v,a,b)=>typeof v=='string'?v.slice(a,b).toWellFormed():v.slice(a,b);",
    Number => "const $num=s=>{s=s.trim();if(!/^[+-]?(\\d+\\.?\\d*|\\.\\d+)([eE][+-]?\\d+)?$/.test(s))return null;const n=+s;return isFinite(n)&&(n||!/[1-9]/.test(s.split(/e/i)[0]))?n:null};",
    Parsed => include_str!("number-rows.js"),
    Fixed => "const $fixed=(n,d)=>isFinite(n)?n.toFixed(d):'';",
    Decimal => concat!(
        "const $group=Intl.NumberFormat('en-US').format;",
        "const $decimal=n=>Number.isFinite(n)?$group(n):'';",
    ),
    // Style and currency or digit count are literals, so each page bounds its own cache.
    Styled => concat!(
        "const $formats=Object.create(null);",
        "const $styled=(n,s,c)=>Number.isFinite(n)?($formats[s+c]??=Intl.NumberFormat('en-US',",
        "s==='compact'?{notation:s,roundingMode:'trunc',signDisplay:'negative'}:",
        "s==='currency'?{style:s,currency:c}:",
        // An omitted percent precision is the empty string, which converts to zero.
        "{style:s,minimumFractionDigits:+c,maximumFractionDigits:+c}).format)(n):'';",
    ),
    Range => range_source(false, false),
    RangeLimit => range_source(false, true),
    // Adding a day to a positive remainder can round a fractional offset up to the next minute.
    Time => "const $time=(t,o,s)=>{const w=Math.trunc(t)+o*6e4;if(!(Math.abs(o)<=1080&&w>=-621355968e5&&w<=253402300799999))return'';const m=(w%864e5+(w<0?864e5:0))%864e5/6e4|0,h=m/60|0,d=h%12||12;return(s=='2-digit'&&d<10?'0':'')+d+':'+String(m%60).padStart(2,'0')+(h<12?' AM':' PM')};",
    Sort => "const $sort=(a,k,d)=>{const c=(x,y)=>(x=x!==x?0:x,y=y!==y?0:y,x<y?-1:x>y?1:0);return a.map((_,i)=>i).sort((i,j)=>d?c(k[j],k[i]):c(k[i],k[j])).map(i=>a[i])};",
    EscapeHtml => concat!(
        r#"const $entities={'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'};"#,
        "const $escapeHtml=s=>{if(s.length*6>$htmlLimit){",
        "let bytes=0;for(const c of s){const n=c.codePointAt(0);",
        "bytes+=$entities[c]?.length??(n<128?1:n<2048?2:n<65536?3:4);",
        "if(bytes>$htmlLimit)throw Error('StringTooLong')}}",
        r#"return s.replace(/[&<>"']/g,c=>$entities[c])};"#,
    ),
    StringExtent => concat_limit(),
    CheckedConcat => "const $concat=(a,b,limit)=>{if(!$fits(a,b,limit))throw Error('StringTooLong');return a+b};",
    CheckedText => "const $checkedText=(v,limit)=>{if(!$fits(v,'',limit))throw Error('StringTooLong');return v};",
    CheckedJoin => concat!(
        "function $checkedJoin(items,sep,limit){if(!items.length)return '';",
        "const gaps=items.length-1,size=s=>{let n=0;for(const c of s){const v=c.codePointAt(0);n+=v<128?1:v<2048?2:v<65536?3:4}return n};",
        "let n=gaps*sep.length;for(const s of items)n+=String(s).length;",
        "if(n*3>limit){if(n>limit)throw Error('StringTooLong');n=gaps*size(sep);",
        "for(const s of items){n+=size(String(s));if(n>limit)throw Error('StringTooLong')}}return items.join(sep)};"
    ),
    CheckedList => concat!(
        "function $checkedList(value,maxBytes,maxNodes,maxDepth){let bytes=0,nodes=0;",
        measure_value!(),
        "measure(value,0);return value};"
    ),
    InvalidLength => concat!(
        "function $invalidLength(p){const e=Error('Invalid '+p+'. Bind a number or choose literal lengths');",
        "let handled=false;e.handleLength=()=>{handled=true};",
        "queueMicrotask(()=>{if(!handled)reportError(e)});throw e;}"
    ),
    Finite => include_str!("finite.js"),
    FiniteParts => include_str!("finite-parts.js"),
    Data => include_str!("dataset.js"),
    CalendarDiff => include_str!("calendar-diff.js"),
    Date => include_str!("format-date.js"),
    Weekday => concat!(
        "function $weekday(v,o,s){const key=$date(v,o,'iso');if(!key)return '';",
        "const name=['Sunday','Monday','Tuesday','Wednesday','Thursday','Friday','Saturday'][new Date(key).getUTCDay()];",
        "return s==='weekday'?name:name[0]}",
    ),
    Day => include_str!("format-day.js"),
    SelectIds => include_str!("select-ids.js"),
}

impl Helper {
    pub(crate) const fn measure_value() -> &'static str {
        measure_value!()
    }

    pub(crate) fn require(self, plan: &Plan) {
        let bits = &plan.facts.expr_helpers;
        bits.set(bits.get().with(self));
    }

    pub(crate) fn needed(self, plan: &Plan) -> bool {
        plan.facts.expr_helpers.get().has(self)
    }
}

/// The printed form of a call, given the arguments the build knows.
pub(crate) fn call_form(
    f: Stdlib,
    known: impl Fn(usize) -> Option<Value>,
) -> (Disposition, Option<Helper>) {
    use Helper::*;
    let is_text = |i: usize, text: &str| known(i).is_some_and(|v| v.as_str() == Some(text));
    if f == Stdlib::FormatDate && (is_text(2, "weekday") || is_text(2, "weekday-narrow")) {
        return (Disposition::Lowered("$weekday({0},{1},{2})"), Some(Weekday));
    }
    if f == Stdlib::FormatNumber && !(is_text(1, "decimal") && is_text(2, "")) {
        return (Disposition::Lowered("$styled({0},{1},{2})"), Some(Styled));
    }
    // The compiler fills in the largest double for an end the call omits.
    if f == Stdlib::Slice && known(2) == Some(Value::Number(f64::MAX)) {
        return (Disposition::Lowered("$slice({0},{1})"), Some(Slice));
    }
    let helper = match f {
        Stdlib::Slice => Some(Slice),
        Stdlib::ParseNumber => Some(Number),
        Stdlib::ToFixed => Some(Fixed),
        Stdlib::FormatNumber => Some(Decimal),
        Stdlib::Range => Some(Range),
        Stdlib::CalendarDiff => Some(CalendarDiff),
        Stdlib::FormatTime => Some(Time),
        Stdlib::FormatDate => Some(Date),
        Stdlib::FormatDay => Some(Day),
        Stdlib::SortBy => Some(Sort),
        Stdlib::EscapeHtml => Some(EscapeHtml),
        _ => None,
    };
    (function(f), helper)
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Helpers {
    bits: u32,
    mapped: bool,
}

impl Helpers {
    pub(crate) fn with(mut self, helper: Helper) -> Self {
        use Helper::*;
        self.bits |= 1 << helper as u8;
        match helper {
            Parsed => self.with(Number),
            CheckedConcat | CheckedText => self.with(StringExtent),
            Day => self.with(Date).with(Time),
            Weekday => self.with(Date),
            _ => self,
        }
    }

    pub(crate) fn with_mapped_range(mut self) -> Self {
        self.mapped = true;
        self.with(Helper::Range)
    }

    pub(crate) fn has(self, helper: Helper) -> bool {
        self.bits & (1 << helper as u8) != 0
    }

    pub(crate) fn union(self, other: Self) -> Self {
        Self {
            bits: self.bits | other.bits,
            mapped: self.mapped || other.mapped,
        }
    }

    pub(crate) fn definitions(self, development: bool, has_equality: bool) -> Checked<String> {
        use Helper::*;
        let mut definitions = String::new();
        for &helper in Helper::ALL {
            if !self.has(helper) {
                continue;
            }
            match helper {
                Data => definitions.push_str(&super::dataset::definitions()),
                Range => {
                    let limited = self.has(RangeLimit);
                    if limited {
                        definitions.push_str(&format!(
                            "const $rangeLimit={};",
                            exact_plan::bytecode::MAX_LIST_STEPS
                        ));
                    }
                    definitions.push_str(range_source(self.mapped, limited));
                }
                RangeLimit => (),
                EscapeHtml => definitions.push_str(&format!(
                    "const $htmlLimit={};{}",
                    exact_plan::strings::MAX_STRING,
                    EscapeHtml.source(),
                )),
                Equal if has_equality => (),
                Number if development => {
                    definitions.push_str(&crate::turn_work::number(Number.source())?)
                }
                _ => definitions.push_str(helper.source()),
            }
        }
        Ok(definitions)
    }
}

fn concat_limit() -> &'static str {
    concat!(
        "const $fits=(a,b,limit)=>{const length=a.length+b.length;",
        "if(length*3<=limit)return true;if(length>limit)return false;",
        "let bytes=0;for(const s of [a,b])for(const c of s){const n=c.codePointAt(0);",
        "bytes+=n<128?1:n<2048?2:n<65536?3:4;if(bytes>limit)return false}return true};",
    )
}

pub(crate) fn concat_fits(left: &str, right: &str) -> String {
    format!("$fits({left},{right},{})", exact_plan::strings::MAX_STRING)
}

pub(crate) fn checked_concat(left: &str, right: &str) -> String {
    format!(
        "$concat({left},{right},{})",
        exact_plan::strings::MAX_STRING
    )
}
