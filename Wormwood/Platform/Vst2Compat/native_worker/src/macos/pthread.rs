//! Process-local Darwin pthread controls for the serial Intel guest.
use super::{
    guest::{GateCall, GateValue, Guest, GuestCallback},
    macho::Architecture,
};
use std::collections::{BTreeMap, BTreeSet};

const MUTEX_BYTES: usize = 64;
const MUTEX_INITIALIZER: u64 = 0x32aa_aba7;
const ONCE_INITIALIZER: u64 = 0x30b1_bcba;
const MAX_LOCKS: usize = 4_096;
const MAX_PENDING_ONCE: usize = 64;
const EBUSY: u64 = 16;
const EPERM: u64 = 1;

#[derive(Clone, Copy)]
pub(super) enum PthreadCall {
    Init,
    Destroy,
    Lock,
    TryLock,
    Unlock,
    Once,
}

impl PthreadCall {
    pub(super) fn from_symbol(name: &str, arch: Architecture) -> Option<Self> {
        if arch != Architecture::X86_64 {
            return None;
        }
        Some(match name {
            "_pthread_mutex_init" => Self::Init,
            "_pthread_mutex_destroy" => Self::Destroy,
            "_pthread_mutex_lock" => Self::Lock,
            "_pthread_mutex_trylock" => Self::TryLock,
            "_pthread_mutex_unlock" => Self::Unlock,
            "_pthread_once" => Self::Once,
            _ => return None,
        })
    }
}

#[derive(PartialEq, Eq)]
struct OnceFrame {
    gate: u64,
    stack: u64,
    initializer: u64,
}

#[derive(Default)]
pub(super) struct Pthreads {
    locked: BTreeSet<u64>,
    pending_once: BTreeMap<u64, OnceFrame>,
}

impl Pthreads {
    pub(super) fn invoke(
        &mut self,
        guest: &mut Guest,
        routine: PthreadCall,
        call: &GateCall,
    ) -> Result<GateValue, String> {
        let [address, attribute, ..] = call.args;
        if matches!(routine, PthreadCall::Once) {
            return self.once(guest, address, call);
        }
        let mut mutex = [0; MUTEX_BYTES];
        guest.read(address, &mut mutex)?;

        if matches!(routine, PthreadCall::Init) {
            if attribute != 0 {
                return Err("Guest pthread mutex attributes are unsupported".into());
            }
            if self.locked.contains(&address) {
                return Ok(GateValue::Integer(EBUSY));
            }
            mutex.fill(0);
            mutex[..8].copy_from_slice(&MUTEX_INITIALIZER.to_le_bytes());
            guest.write(address, &mutex)?;
            return Ok(GateValue::Integer(0));
        }
        if mutex[..8] != MUTEX_INITIALIZER.to_le_bytes() {
            return Err("Unsupported or uninitialized guest pthread mutex".into());
        }
        let status = match routine {
            PthreadCall::Destroy => {
                if self.locked.contains(&address) {
                    EBUSY
                } else {
                    guest.write(address, &[0; MUTEX_BYTES])?;
                    0
                }
            }
            PthreadCall::Unlock => {
                if self.locked.remove(&address) {
                    0
                } else {
                    EPERM
                }
            }
            PthreadCall::Lock | PthreadCall::TryLock => {
                if self.locked.contains(&address) {
                    if matches!(routine, PthreadCall::TryLock) {
                        return Ok(GateValue::Integer(EBUSY));
                    }
                    return Err("Guest would deadlock on a nonrecursive pthread mutex".into());
                }
                if self.locked.len() >= MAX_LOCKS {
                    return Err("Guest pthread mutex limit exceeded".into());
                }
                self.locked.insert(address);
                0
            }
            _ => unreachable!("init and once handled above"),
        };
        Ok(GateValue::Integer(status))
    }

    fn once(
        &mut self,
        guest: &mut Guest,
        address: u64,
        call: &GateCall,
    ) -> Result<GateValue, String> {
        let initializer = call.args[1];
        let mut control = [0; 16];
        guest.read(address, &mut control)?;
        if initializer == 0 || control[..8] != ONCE_INITIALIZER.to_le_bytes() {
            return Err("Unsupported guest pthread_once control".into());
        }
        let state_address = address
            .checked_add(8)
            .ok_or("Guest pthread_once address overflow")?;
        let state = u64::from_le_bytes(control[8..].try_into().unwrap());
        let frame = OnceFrame {
            gate: call.address,
            stack: call.caller_stack,
            initializer,
        };
        match state {
            0 if !self.pending_once.contains_key(&address) => {
                if self.pending_once.len() >= MAX_PENDING_ONCE {
                    return Err("Guest pthread_once nesting limit exceeded".into());
                }
                guest.write(state_address, &1_u64.to_le_bytes())?;
                self.pending_once.insert(address, frame);
                Ok(GateValue::CallThenResumeGate(GuestCallback {
                    address: initializer,
                    argument: None,
                }))
            }
            // Only the gate runner restores the suspended caller's original
            // frame after a callback. Recursive calls use a nested frame.
            1 if self.pending_once.get(&address) == Some(&frame) => {
                guest.write(state_address, &2_u64.to_le_bytes())?;
                self.pending_once.remove(&address);
                Ok(GateValue::Integer(0))
            }
            2 if !self.pending_once.contains_key(&address) => Ok(GateValue::Integer(0)),
            _ => Err("Recursive or invalid guest pthread_once initialization".into()),
        }
    }
}
