//! The bytes that app.ts sends to a module and gets back (LLP 1172.008.003 D3). The engine gives
//! them beside a call's plan value, so they do not fill the memory of a script as text. A module
//! takes and answers with base64 text, which only a type tells from other text.
use base64::{engine::general_purpose::STANDARD, Engine};
use exact_js_ibex::carrier::arrays::{frame, split};
use exact_module_schema::{FieldDecl, ModuleSchema, OperationDecl, TypeRef};
use exact_plan::Value;
use std::sync::Arc;

/// The longest array, whose text is the longest that a plan value can have.
const MOST: usize = 48 << 20;

/// One operation, in the types of `module.contract`.
pub(super) struct Typed {
    pub schema: Arc<ModuleSchema>,
    pub operation: String,
}

impl Typed {
    /// The plan value of a script's `args`, with the text of each array in its place.
    pub fn arguments(&self, args: &[u8]) -> Result<Value, String> {
        let (arrays, value) = split(args)?;
        let value = plan(value)?;
        let args = &self.operation()?.args;
        let Value::List(options) = &value else {
            return Err("expected a module argument list".into());
        };
        let text = &mut |place: &str| {
            let index = place.strip_prefix('@').and_then(|n| n.parse().ok());
            let array = index.and_then(|n: usize| arrays.get(n));
            let array = array.ok_or("a module argument has no bytes")?;
            Ok(Value::str(&STANDARD.encode(array)))
        };
        let options = options.iter().map(|o| self.record(args, o, &mut *text));
        Ok(Value::list(options.collect::<Result<_, _>>()?))
    }

    /// The `reply` of a module as the engine takes it, with its arrays beside it.
    pub fn reply(&self, reply: &[u8]) -> Result<Vec<u8>, String> {
        // A plan value has no longer text than that of a 48 MiB array.
        let value = plan(reply).map_err(|error| match reply.len() * 3 / 4 >> 20 {
            size @ 48.. => format!("the module answered with {size} MiB, and an array of a call can have at most 48 MiB"),
            _ => error,
        })?;
        self.framed(&value, |value| value)
    }

    /// One `value` of a stream, in the list that the engine takes.
    pub fn sent(&self, value: &Value) -> Result<Vec<u8>, String> {
        self.framed(value, |value| Value::list(vec![value]))
    }

    fn framed(&self, value: &Value, wrap: fn(Value) -> Value) -> Result<Vec<u8>, String> {
        let mut arrays = Vec::new();
        let place = &mut |text: &str| {
            let bytes = STANDARD.decode(text);
            let bytes = bytes.map_err(|_| "a module answered with invalid bytes")?;
            if bytes.len() > MOST {
                return Err(format!(
                    "the module sent {} bytes, and an array of a stream can have at most 48 MiB",
                    bytes.len()
                ));
            }
            arrays.push(bytes);
            Ok(Value::str(&format!("@{}", arrays.len() - 1)))
        };
        let value = self.turn(&self.operation()?.result, value, place)?;
        Ok(frame(&arrays, &wrap(value).to_bytes()))
    }

    fn operation(&self) -> Result<&OperationDecl, String> {
        let mut operations = self.schema.operations.iter();
        let found = operations.find(|op| op.name == self.operation);
        found.ok_or_else(|| "unknown module operation".into())
    }

    /// `value` with each text of bytes turned.
    fn turn(&self, ty: &TypeRef, value: &Value, turn: Turn) -> Result<Value, String> {
        match (ty, value) {
            (TypeRef::Option { inner }, Value::Option(Some(value))) => {
                Ok(Value::Option(Some(self.turn(inner, value, turn)?.into())))
            }
            (TypeRef::Bytes { .. }, value) => turn(value.as_str().ok_or("expected bytes")?),
            (TypeRef::List { item, .. }, Value::List(items)) => {
                let items = items.iter().map(|value| self.turn(item, value, &mut *turn));
                Ok(Value::list(items.collect::<Result<_, _>>()?))
            }
            (TypeRef::Named { name }, Value::Record(_)) => {
                let shape = self.schema.shapes.iter().find(|shape| shape.name == *name);
                self.record(&shape.ok_or("unknown record")?.fields, value, turn)
            }
            _ => Ok(value.clone()),
        }
    }

    /// The plan has the values of a record in the order of their names.
    fn record(&self, fields: &[FieldDecl], value: &Value, turn: Turn) -> Result<Value, String> {
        let mut fields: Vec<_> = fields.iter().collect();
        fields.sort_by(|a, b| a.name.cmp(&b.name));
        let values = match value {
            Value::Record(values) if values.len() == fields.len() => values,
            _ => return Err("a module record has other fields".into()),
        };
        let values = fields.iter().zip(values.iter());
        let values = values.map(|(field, value)| self.turn(&field.ty, value, &mut *turn));
        Ok(Value::record(values.collect::<Result<_, _>>()?))
    }
}

type Turn<'a> = &'a mut dyn FnMut(&str) -> Result<Value, String>;

fn plan(bytes: &[u8]) -> Result<Value, String> {
    Value::from_bytes(bytes).map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "arrays/tests.rs"]
mod tests;
