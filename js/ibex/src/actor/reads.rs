//! Each published value needs a new pull from the owner of the resource.
//! Keep the iterator rooted separately so return() can interrupt a pending read.
use super::*;
use ibex_vm::object::get_prop_result;

/// An iterator that always has another value cannot keep the other calls waiting for ever.
pub(super) const PULLS_BEFORE_REPLY: usize = 64;

pub enum ActorRead {
    Open,
    Value(Vec<u8>),
    End,
}

#[derive(Default)]
pub(super) struct Reader {
    pub waiting: bool,
    answered: bool,
}

impl IbexActorRuntime {
    pub fn take_reads(&mut self) -> Vec<(ActorTicket, ActorRead)> {
        std::mem::take(&mut self.reads)
    }

    pub(super) fn awaits_pull(&self) -> bool {
        self.realm.as_ref().is_some_and(|realm| {
            let mut readers = realm.pending.iter().filter_map(|call| call.reader.as_ref());
            readers.any(|reader| !reader.waiting)
        })
    }

    /// The owner accepted the previous value or revoked the ticket.
    pub fn resume_read(&mut self, ticket: &ActorTicket, cancel: bool) {
        let Some(realm) = &self.realm else { return };
        let Some(i) = realm.pending.iter().position(|p| &p.ticket == ticket) else {
            return;
        };
        if let Some(reader) = &realm.pending[i].reader {
            if cancel {
                self.run_local(Input::Cancel(i));
            } else if !reader.waiting {
                self.pulls += usize::from(!self.replies.is_empty());
                self.run_local(Input::Read(i));
            }
        }
    }
}

impl Turn<'_> {
    pub(super) fn remove(&mut self, root: usize) {
        let handles = &mut self.vm.roots.handles;
        handles.swap_remove(root + 1);
        handles.swap_remove(root);
    }

    fn property(&mut self, root: usize, name: &str) -> Result<JsValue, RuntimeFault> {
        let atom = self.vm.roots.atoms.intern(name);
        let value = self.vm.root_at(root);
        get_prop_result(self.vm, value, atom, None)
            .map_err(|e| crate::exc_fault(self.config, crate::exc_facts(self.vm, e)))
    }

    pub(super) fn iterator(&mut self, root: usize) -> Result<bool, RuntimeFault> {
        if !self.vm.root_at(root).is_object() {
            return Ok(false);
        }
        let next = self
            .property(root, "next")
            .map(|v| crate::is_callable(self.vm, v));
        self.drain(next)
    }

    fn invoke_reader(&mut self, root: usize, method: &str) -> Result<(), RuntimeFault> {
        let result = self.property(root, method).and_then(|f| {
            if method == "return" && (f.is_undefined() || f.is_null()) {
                return Ok(());
            }
            let iterator = self.vm.root_at(root);
            let answer = self
                .vm
                .call_value(f, iterator, &[])
                .map_err(|e| crate::exc_fault(self.config, crate::exc_facts(self.vm, e)))?;
            self.vm.roots.handles[root + 1] = answer;
            self.vm.mark_promise_rejection_observed(answer);
            Ok(())
        });
        self.drain(result)
    }

    pub(super) fn next(&mut self, root: usize) -> Result<(), RuntimeFault> {
        self.invoke_reader(root, "next")
    }

    pub(super) fn close_after(
        &mut self,
        root: usize,
        fault: &RuntimeFault,
    ) -> Result<(), RuntimeFault> {
        if !fault.retires_vm() {
            self.close(root)?;
        }
        Ok(())
    }

    pub(super) fn close(&mut self, root: usize) -> Result<(), RuntimeFault> {
        if let Err(fault) = self.invoke_reader(root, "return") {
            if fault.retires_vm() {
                return Err(fault);
            }
            self.report(fault);
        }
        Ok(())
    }

    pub(super) fn step(
        &mut self,
        root: usize,
        source: &str,
        shape: Option<&Shape>,
        rows: &mut Rows,
        reader: &mut Reader,
    ) -> Result<ActorRead, RuntimeFault> {
        let slot = root + 1;
        let value = self.vm.root_at(slot);
        let step = crate::unwrap_promise(self.vm, value, source, self.config)?;
        if !step.is_object() {
            return Err(RuntimeFault::runtime_error(
                "Iterator result is not an object",
            ));
        }
        self.vm.roots.handles[slot] = step;
        let done = self.property(slot, "done").map(|value| unsafe {
            ibex_vm::string::value_to_bool(self.vm.heap.cage_base(), value)
        });
        if self.drain(done)? {
            reader.waiting = false;
            if !reader.answered {
                return Err(RuntimeFault::runtime_error("Stream ended without a reply"));
            }
            return Ok(ActorRead::End);
        }
        let value = self.property(slot, "value").map(|value| {
            self.vm.roots.handles[slot] = value;
        });
        self.drain(value)?;
        let bytes = self.encode(slot, source, shape, rows);
        let bytes = self.screened(bytes)?;
        self.vm.roots.handles[slot] = JsValue::UNDEFINED;
        reader.answered = true;
        reader.waiting = false;
        Ok(ActorRead::Value(bytes))
    }
}
