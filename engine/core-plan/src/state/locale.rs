//! A session retains its system choice so an empty preference can restore it.
//! The committed root slots are the only authority for the current table.
use super::*;
use exact_core_data::host_facts::HostFacts;
use exact_plan::strings::format_tag;

pub(super) struct Device {
    pub(super) system: StrId,
    regional: String,
    pub(super) overridden: bool,
}

impl Device {
    pub(super) fn sample(
        plan: &Plan,
        facts: Option<&HostFacts>,
        old: Option<&Self>,
    ) -> Option<Box<Self>> {
        plan.locale?;
        let languages = facts.map_or(&[][..], |f| {
            if f.preferred_languages.is_empty() {
                core::slice::from_ref(&f.locale)
            } else {
                f.preferred_languages.as_slice()
            }
        });
        let system = plan.resolve_languages(languages)?;
        let regional = facts.map_or("", regional);
        if old.is_some_and(|d| d.system == system && d.regional == regional) {
            return None;
        }
        Some(Box::new(Self {
            system,
            regional: regional.to_owned(),
            overridden: old.is_some_and(|d| d.overridden),
        }))
    }

    pub(super) fn format(&self, plan: &Plan, table: &str) -> Option<(SlotsId, Value)> {
        Some((plan.format?, Value::str(&format_tag(table, &self.regional))))
    }

    pub(super) fn command(
        &self,
        plan: &Plan,
        args: &[Value],
        pc: usize,
        writes: &mut Vec<(SlotsId, Value)>,
    ) -> Result<bool, Trap> {
        let [arg] = args else {
            return Err(Trap::Malformed { pc });
        };
        let preference = arg
            .as_str()
            .filter(|tag| exact_plan::strings::valid_preference(tag))
            .ok_or(Trap::TypeMismatch {
                pc,
                op: Opcode::Command,
            })?;
        let table = if preference.is_empty() {
            plan.str(self.system)
        } else {
            plan.resolve_locale(preference)
                .ok_or(Trap::Malformed { pc })?
        };
        writes.push((
            plan.locale.ok_or(Trap::Malformed { pc })?,
            Value::str(table),
        ));
        writes.extend(self.format(plan, table));
        Ok(!preference.is_empty())
    }
}

fn regional(facts: &HostFacts) -> &str {
    if facts.format_locale.is_empty() {
        &facts.locale
    } else {
        &facts.format_locale
    }
}

/// Refresh only the exactTime readers of the resolved table. The caller restores
/// the previous projection if any later part of this turn refuses.
pub(super) fn project(
    plan: &Plan,
    state: &mut State,
    writes: &[(SlotsId, Value)],
    demands: &mut BTreeMap<usize, Demand>,
) -> Option<String> {
    let id = plan.locale?;
    let tag = writes
        .iter()
        .rev()
        .find(|(slot, _)| *slot == id)?
        .1
        .as_str()?;
    let data = state.data.as_mut()?;
    if data.host_facts()?.resolved_locale == tag {
        return None;
    }
    for &i in data.host_fact_rows() {
        let row = &plan.resources[i];
        if plan.str(row.source) == "exactTime"
            && plan.field_index(row.ty, "resolvedLocale").is_some()
        {
            demands.insert(i, Demand::Refresh);
        }
    }
    data.replace_resolved_locale(tag.to_owned())
}

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// The resolved table and its baked script direction.
    pub fn locale(&self) -> Option<(&str, crate::Direction)> {
        let name = self.slot(self.plan.locale?)?.as_str()?;
        let row = self
            .plan
            .locales
            .iter()
            .find(|row| self.plan.str(row.name) == name)?;
        Some((
            name,
            if row.rtl {
                crate::Direction::Rtl
            } else {
                crate::Direction::Ltr
            },
        ))
    }
}
