//! Process-local C++ and C exit handlers for Intel guest code.
use super::{
    guest::{GateValue, GuestCallback},
    macho::Architecture,
};

const MAX_HANDLERS: usize = 4096;

#[derive(Clone, Copy)]
pub(super) enum ExitCall {
    Register,
    RegisterC,
    Finalize,
}

impl ExitCall {
    /// The old CRT looks up these functions at runtime. Some plug-ins also
    /// define a local wrapper of the same name, so keep the system gates
    /// independent of relocations against the plug-in's own symbol table.
    pub(super) const EXPORTS: [(&'static str, Self); 3] = [
        ("___cxa_atexit", Self::Register),
        ("_atexit", Self::RegisterC),
        ("___cxa_finalize", Self::Finalize),
    ];
}

struct Handler {
    callback: GuestCallback,
    dso: u64,
}

#[derive(Default)]
pub(super) struct ExitHandlers(Vec<Handler>);

impl ExitHandlers {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn invoke(
        &mut self,
        routine: ExitCall,
        arch: Architecture,
        args: [u64; 6],
    ) -> GateValue {
        let [first, argument, dso, ..] = args;
        match routine {
            ExitCall::Register | ExitCall::RegisterC => {
                if first == 0 || self.0.len() >= MAX_HANDLERS {
                    return GateValue::Integer(u64::MAX);
                }
                let has_argument = matches!(routine, ExitCall::Register);
                self.0.push(Handler {
                    callback: GuestCallback {
                        address: first,
                        argument: has_argument.then_some(argument),
                    },
                    dso: if has_argument { dso } else { 0 },
                });
                GateValue::Integer(0)
            }
            ExitCall::Finalize if arch == Architecture::X86_64 => {
                // Pop each handler before the guest runs. Reenter the gate
                // with the saved arguments so new registrations run in order.
                match self
                    .0
                    .iter()
                    .rposition(|entry| first == 0 || first == entry.dso)
                {
                    Some(index) => GateValue::CallThenResumeGate(self.0.remove(index).callback),
                    None => GateValue::Integer(0),
                }
            }
            ExitCall::Finalize => {
                // The legacy i386 runtime takes a snapshot for explicit
                // finalize. Any new handlers remain pending for the next call.
                let mut selected = Vec::new();
                self.0.retain(|entry| {
                    let matches = first == 0 || first == entry.dso;
                    if matches {
                        selected.push(GuestCallback {
                            address: entry.callback.address,
                            argument: entry.callback.argument,
                        });
                    }
                    !matches
                });
                selected.reverse();
                GateValue::CallBatch(selected)
            }
        }
    }
}
