//! What `exact-windows` links for a plan it did not build (LLP 1197 D1).
use exact_plan::Plan;

pub(crate) fn decode(bytes: &[u8]) -> Result<Plan, String> {
    Plan::decode_admitted::<{ crate::LINKS.admitted_tables_mask() }>(bytes)
        .map_err(|e| format!("rebuild with contract build --target windows: {e:?}"))
}

impl crate::Program {
    /// Use the same admission for a development check and a window.
    pub fn preview(bytes: &[u8], url: &str) -> Result<Self, String> {
        let plan = decode(bytes)?;
        #[cfg(feature = "fields")]
        if has_input(&plan) {
            return Self::checked(plan, url, &Preview);
        }
        Self::admit(plan, url)
    }
}

#[cfg(feature = "fields")]
pub(crate) fn has_input(plan: &Plan) -> bool {
    use exact_core_plan::vocab::NodeType;
    plan.nodes
        .iter()
        .any(|node| node.node_type == NodeType::TextInput as u8)
}

/// One native input and no application functions.
#[cfg(feature = "fields")]
pub struct Preview;

#[cfg(feature = "fields")]
impl crate::Calls for Preview {
    fn call(&mut self, source: &str, args: &[exact_plan::Value], answer: crate::Answer) {
        ().call(source, args, answer);
    }
}

#[cfg(feature = "fields")]
impl crate::Sources for Preview {
    const NAMES: &'static [&'static str] = &[];
    const SINGLE_INPUT: bool = true;
}
