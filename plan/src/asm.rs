//! A bytecode assembler for the expression VM.
//!
//! @ref LLP 1004 D2 (the opcode table is the one authority)
//!
//! Emits opcodes with their declared operand layouts and resolves forward
//! jumps by label, so a compiler never writes a raw byte. The result of
//! [`Asm::finish`] is a code body ending in `Return`, the shape
//! `Plan::check_code` verifies.

use crate::bytes::{SmallStack, Writer};
use crate::generated::{Opcode, Operand, Stdlib};
use crate::{ActionsId, DerivesId, MutationsId, ResourcesId, SlotsId, StrId, TypesId};
use alloc::vec::Vec;

/// A forward-jump label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Label(usize);

/// One operand value, matching an [`Operand`] layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Arg {
    /// A `u8`.
    U8(u8),
    /// A `u16`.
    U16(u16),
    /// A `u32`.
    U32(u32),
    /// An `f64`.
    F64(f64),
    /// A string index.
    Str(StrId),
    /// An enum ordinal.
    Enum(u8),
    /// A row index.
    Idx(u32),
}

const INLINE_LABELS: usize = 4;

/// Assembles one code body.
#[derive(Debug, Default)]
pub struct Asm {
    w: Writer,
    labels: SmallStack<Option<u32>, INLINE_LABELS>,
    patches: SmallStack<(usize, usize), INLINE_LABELS>,
}

macro_rules! emit_wrapped {
    ($($(#[$doc:meta])* $name:ident($arg:ty, $op:ident);)*) => {
        $(
            $(#[$doc])*
            #[inline]
            pub fn $name(&mut self, v: $arg) -> &mut Self {
                self.emit(Opcode::$op, &v.0.to_le_bytes())
            }
        )*
    };
}

macro_rules! emit_int {
    ($($(#[$doc:meta])* $name:ident($arg:ty, $op:ident);)*) => {
        $(
            $(#[$doc])*
            #[inline]
            pub fn $name(&mut self, v: $arg) -> &mut Self {
                self.emit(Opcode::$op, &v.to_le_bytes())
            }
        )*
    };
}

impl Asm {
    /// Empty.
    #[inline]
    pub fn new() -> Asm {
        Asm::default()
    }

    /// Current byte offset.
    #[inline]
    pub fn position(&self) -> u32 {
        self.w.len() as u32
    }

    #[inline]
    fn emit(&mut self, op: Opcode, tail: &[u8]) -> &mut Self {
        self.w.push_op(op as u8, tail);
        self
    }

    /// Emit `op` with `args`, which must match its declared operand layout.
    pub fn op(&mut self, op: Opcode, args: &[Arg]) -> &mut Self {
        let layout = op.operands();
        assert_eq!(
            layout.len(),
            args.len(),
            "{op:?} takes {} operands",
            layout.len()
        );
        self.emit(op, &[]);
        for (operand, arg) in layout.iter().zip(args) {
            match (operand, arg) {
                (Operand::U8, Arg::U8(v)) => self.w.u8(*v),
                (Operand::U16, Arg::U16(v)) => self.w.u16(*v),
                (Operand::U32, Arg::U32(v)) => self.w.u32(*v),
                (Operand::F64, Arg::F64(v)) => self.w.f64(*v),
                (Operand::Str, Arg::Str(v)) => self.w.u32(v.0),
                (Operand::Enum(_), Arg::Enum(v)) => self.w.u8(*v),
                (Operand::Idx(_), Arg::Idx(v)) => self.w.u32(*v),
                (operand, arg) => panic!("{op:?}: operand {operand:?} given {arg:?}"),
            }
        }
        self
    }

    /// Push a number.
    #[inline]
    pub fn number(&mut self, n: f64) -> &mut Self {
        self.emit(Opcode::Number, &n.to_le_bytes())
    }

    /// Push a bool.
    #[inline]
    pub fn bool(&mut self, b: bool) -> &mut Self {
        self.emit(Opcode::Bool, &[b as u8])
    }

    /// Call a roster function; its arity's worth of arguments are on the stack.
    #[inline]
    pub fn call(&mut self, f: Stdlib) -> &mut Self {
        self.emit(Opcode::Call, &[f as u8])
    }

    emit_wrapped! {
        /// Call a shared arithmetic function with its arguments on the stack.
        #[cfg(exact_functions)]
        call_fn(crate::FunctionsId, CallFn);
        /// Push a string.
        str(StrId, Str);
        /// Push a slot's value.
        load_slot(SlotsId, LoadSlot);
        /// Push a derive's value.
        load_derive(DerivesId, LoadDerive);
        /// Push a resource's value.
        load_resource(ResourcesId, LoadResource);
        /// Build a record of type `ty` from the top `n` values (n = its field count).
        record(TypesId, Record);
        /// Pop into a slot.
        store_slot(SlotsId, StoreSlot);
        /// Re-request a resource with its current arguments.
        refresh(ResourcesId, Refresh);
        /// Push whether a resource has a request in flight.
        pending_resource(ResourcesId, PendingResource);
        /// Push whether a mutation has a request in flight.
        pending_mutation(MutationsId, PendingMutation);
        /// Whether the mutation's most recent send failed.
        failed_mutation(MutationsId, FailedMutation);
        /// The mutation's most recent failure, or none.
        failure_mutation(MutationsId, FailureMutation);
        /// Push whether a resource's latest request for its current arguments failed.
        failed_resource(ResourcesId, FailedResource);
        /// Push `none`, or `some` of why a resource's latest request for its
        /// current arguments failed (LLP 1109 D3).
        failure_resource(ResourcesId, FailureResource);
        /// Push whether a resource shows an answer to its current call arguments
        /// (LLP 1161.001 D1).
        current_resource(ResourcesId, CurrentResource);
    }

    emit_int! {
        /// Push an action parameter.
        load_param(u16, LoadParam);
        /// Push the `for` item `depth` scopes out.
        load_item(u16, LoadItem);
        /// Push the position of the `for` row `depth` scopes out.
        load_index(u16, LoadIndex);
        /// Push the `match` binding `depth` scopes out.
        load_bound(u16, LoadBound);
        /// Replace the record on top with its field `i`.
        field(u16, Field);
        /// Build a list from the top `n` values.
        list(u32, List);
        /// A native module's props (LLP 1024 D1): the top `n` (key, value)
        /// pairs, keys in canonical order, as one JSON object string.
        native_props(u32, NativeProps);
        /// Push a copy of local `i`.
        load_local(u16, LoadLocal);
    }

    /// Emit a command with `n` arguments from the stack.
    pub fn command(&mut self, name: StrId, n: u16) -> &mut Self {
        self.emit(Opcode::Command, &name.0.to_le_bytes());
        self.w.u16(n);
        self
    }

    /// Run the framed def's action prop `prop` with `n` arguments from the stack.
    pub fn call_action_prop(&mut self, prop: ActionsId, n: u16) -> &mut Self {
        self.emit(Opcode::CallActionProp, &prop.0.to_le_bytes());
        self.w.u16(n);
        self
    }

    /// Send a mutation to `source` with `n` arguments from the stack (LLP 1016).
    pub fn send(&mut self, m: MutationsId, source: StrId, n: u16) -> &mut Self {
        self.emit(Opcode::Send, &m.0.to_le_bytes());
        self.w.u32(source.0);
        self.w.u16(n);
        self
    }

    /// Pop into the locals stack.
    pub fn bind_local(&mut self) -> &mut Self {
        self.emit(Opcode::BindLocal, &[])
    }

    /// Pop the locals stack.
    pub fn drop_local(&mut self) -> &mut Self {
        self.emit(Opcode::DropLocal, &[])
    }

    /// A new unplaced label.
    #[inline]
    pub fn label(&mut self) -> Label {
        Label(self.labels.push(None))
    }

    /// Place `label` here.
    #[inline]
    pub fn place(&mut self, label: Label) -> &mut Self {
        self.labels.set(label.0, Some(self.position()));
        self
    }

    #[inline]
    fn jump_like(&mut self, op: Opcode, label: Label) -> &mut Self {
        let patch_at = self.w.len() + 1;
        self.emit(op, &[0; 4]);
        self.patches.push((patch_at, label.0));
        self
    }

    /// Unconditional jump.
    pub fn jump(&mut self, label: Label) -> &mut Self {
        self.jump_like(Opcode::Jump, label)
    }

    /// Pop a bool; jump when false.
    #[inline]
    pub fn jump_if_false(&mut self, label: Label) -> &mut Self {
        self.jump_like(Opcode::JumpIfFalse, label)
    }

    /// Peek an option; jump when `none` (the value stays for `Unwrap`).
    pub fn jump_if_none(&mut self, label: Label) -> &mut Self {
        self.jump_like(Opcode::JumpIfNone, label)
    }

    /// Pop a list and run the callback body that follows, up to `end`, once
    /// per item (LLP 1017.003 D5): `Map` or `Filter`.
    pub fn each_item(&mut self, op: Opcode, end: Label) -> &mut Self {
        assert!(
            matches!(op, Opcode::Map | Opcode::Filter),
            "{op:?} has no body"
        );
        self.jump_like(op, end)
    }

    /// Emit an operand-free opcode.
    #[inline]
    pub fn simple(&mut self, op: Opcode) -> &mut Self {
        let layout = op.operands();
        assert!(layout.is_empty(), "{op:?} takes {} operands", layout.len());
        self.emit(op, &[])
    }

    /// Terminate with `Return` and resolve every jump.
    #[inline]
    pub fn finish(mut self) -> Vec<u8> {
        self.w.u8(Opcode::Return as u8);
        let Asm { w, labels, patches } = self;
        let mut bytes = w.into_vec();
        for &(at, id) in patches.iter() {
            let target = labels.get(id).expect("every jumped-to label is placed");
            bytes[at..at + 4].copy_from_slice(&target.to_le_bytes());
        }
        bytes
    }

    /// Whether the label is a `u32` jump target (`Jump*` operands are absolute
    /// offsets within the body).
    pub fn is_placed(&self, label: Label) -> bool {
        self.labels.get(label.0).is_some()
    }
}
