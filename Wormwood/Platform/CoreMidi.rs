//! Process-wide CoreMIDI client. The callback only copies short messages.
//! Keep the client alive between projects and drop stale packets on reopening.
use std::{
    ffi::c_void,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    time::{Duration, Instant},
};
type Ptr = *const c_void;
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(a: Ptr, s: *const i8, encoding: u32) -> Ptr;
    fn CFStringGetCString(s: Ptr, out: *mut i8, len: isize, encoding: u32) -> bool;
    fn CFRelease(s: Ptr);
}
#[link(name = "CoreMIDI", kind = "framework")]
unsafe extern "C" {
    static kMIDIPropertyDisplayName: Ptr;
    fn MIDIClientCreate(name: Ptr, notify: Ptr, data: Ptr, client: *mut u32) -> i32;
    fn MIDIClientDispose(client: u32) -> i32;
    fn MIDIInputPortCreate(
        client: u32,
        name: Ptr,
        read: unsafe extern "C" fn(*const u8, Ptr, Ptr),
        data: Ptr,
        port: *mut u32,
    ) -> i32;
    fn MIDIGetNumberOfSources() -> usize;
    fn MIDIGetSource(index: usize) -> u32;
    fn MIDIObjectGetStringProperty(obj: u32, key: Ptr, value: *mut Ptr) -> i32;
    fn MIDIPortConnectSource(port: u32, source: u32, data: Ptr) -> i32;
    fn MIDIPortDisconnectSource(port: u32, source: u32) -> i32;
}
static TX: OnceLock<SyncSender<[u8; 3]>> = OnceLock::new();
static LOST: AtomicBool = AtomicBool::new(false);
unsafe extern "C" fn read(list: *const u8, _: Ptr, _: Ptr) {
    unsafe {
        packets(list, |msg| {
            if TX.get().is_some_and(|tx| tx.try_send(msg).is_err()) {
                LOST.store(true, Ordering::Release);
            }
        });
    }
}
// SAFETY: list must point to a complete MIDIPacketList for this call.
unsafe fn packets(list: *const u8, mut emit: impl FnMut([u8; 3])) {
    // MIDIPacketList uses four-byte packing on macOS. ARM pads packets
    // to four bytes, Intel stores the next one immediately after data.
    unsafe {
        let count = list.cast::<u32>().read_unaligned();
        let mut p = list.add(4);
        for index in 0..count {
            let len = p.add(8).cast::<u16>().read_unaligned() as usize;
            let data = std::slice::from_raw_parts(p.add(10), len);
            super::decode(data, &mut emit);
            if index + 1 == count {
                break;
            }
            let size = 10 + len;
            p = p.add(if cfg!(target_arch = "aarch64") {
                size.next_multiple_of(4)
            } else {
                size
            });
        }
    }
}
#[derive(Default)]
struct Port {
    port: u32,
    sources: Vec<u32>,
    checked: Option<Instant>,
    status: String,
}
impl Port {
    fn refresh(&mut self) {
        if self
            .checked
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        self.checked = Some(Instant::now());
        unsafe {
            if self.port == 0 {
                let name = CFStringCreateWithCString(
                    std::ptr::null(),
                    c"Mirror MIDI".as_ptr(),
                    0x08000100,
                );
                if name.is_null() {
                    return;
                }
                let mut client = 0;
                let mut err =
                    MIDIClientCreate(name, std::ptr::null(), std::ptr::null(), &mut client);
                if err == 0 {
                    err = MIDIInputPortCreate(client, name, read, std::ptr::null(), &mut self.port);
                    if err != 0 {
                        MIDIClientDispose(client);
                        self.port = 0;
                    }
                }
                CFRelease(name);
                if err != 0 {
                    self.status = format!("CoreMIDI unavailable ({err})");
                    return;
                }
            }
            let sources: Vec<_> = (0..MIDIGetNumberOfSources())
                .map(|i| MIDIGetSource(i))
                .filter(|s| *s != 0)
                .collect();
            self.sources.retain(|id| {
                if sources.contains(id) {
                    true
                } else {
                    MIDIPortDisconnectSource(self.port, *id);
                    LOST.store(true, Ordering::Release);
                    false
                }
            });
            let mut names = Vec::new();
            for id in sources {
                if !self.sources.contains(&id) {
                    let err = MIDIPortConnectSource(self.port, id, std::ptr::null());
                    if err != 0 {
                        names.push(format!("Connection failed ({err})"));
                        continue;
                    }
                    self.sources.push(id);
                }
                let mut name = std::ptr::null();
                let mut label = format!("MIDI source {id}");
                if MIDIObjectGetStringProperty(id, kMIDIPropertyDisplayName, &mut name) == 0
                    && !name.is_null()
                {
                    let mut buf = [0i8; 256];
                    if CFStringGetCString(name, buf.as_mut_ptr(), 256, 0x08000100) {
                        label = std::ffi::CStr::from_ptr(buf.as_ptr())
                            .to_string_lossy()
                            .into_owned();
                    }
                    CFRelease(name);
                }
                names.push(label);
            }
            self.status = if names.is_empty() {
                "No MIDI inputs connected".into()
            } else {
                names.join(", ")
            };
        }
    }
}
pub(super) fn poll(status: &mut String, out: &mut Vec<[u8; 3]>) -> bool {
    static INPUT: OnceLock<Mutex<(Port, Receiver<[u8; 3]>)>> = OnceLock::new();
    let mut input = INPUT
        .get_or_init(|| {
            let (tx, rx) = sync_channel(2048);
            let _ = TX.set(tx);
            Mutex::new((Port::default(), rx))
        })
        .lock()
        .unwrap();
    input.0.refresh();
    status.clone_from(&input.0.status);
    out.extend(input.1.try_iter().take(2048));
    LOST.swap(false, Ordering::AcqRel)
}

#[test]
fn external_midi_native_packet_boundaries() {
    unsafe extern "C" {
        fn MIDIPacketListInit(list: *mut u8) -> *mut u8;
        fn MIDIPacketListAdd(
            list: *mut u8,
            size: usize,
            packet: *mut u8,
            time: u64,
            len: usize,
            data: *const u8,
        ) -> *mut u8;
    }
    let mut storage = [0u64; 128];
    let list = storage.as_mut_ptr().cast();
    let mut result = Vec::new();
    unsafe {
        let mut p = MIDIPacketListInit(list);
        for (time, msg) in [(1, [0x90u8, 60, 100]), (2, [0x80, 60, 33])] {
            p = MIDIPacketListAdd(list, 1024, p, time, msg.len(), msg.as_ptr());
            assert!(!p.is_null());
        }
        packets(list, |m| result.push(m));
    }
    assert_eq!(result, [[0x90, 60, 100], [0x80, 60, 33]]);
}
