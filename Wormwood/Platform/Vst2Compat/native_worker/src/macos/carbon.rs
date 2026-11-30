//! Guest-only Carbon editor state and event ABI for i386 plug-ins.
//! Window, port, control and event tokens never represent a host object.

use super::{
    guest::{GateCall, Guest},
    macho::Architecture,
};
use std::{collections::BTreeMap, ops::Range};

pub(super) const CARBON_HANDLE_BYTES: u64 = 64 * 1024;
const STRIDE: u64 = 16;
const MAX_RECORDS: usize = 256;
const MAX_PARAMETER_BYTES: usize = 65_536;
const MAX_PARAMETER_TOTAL: usize = 1024 * 1024;
const MAX_CLASS_NAME: usize = 1024;
const PARAM_ERR: u64 = status(-50);
const CONTROL_NOT_FOUND: u64 = status(-30584);
const EVENT_NOT_HANDLED: u64 = status(-9874);
const EVENT_PARAMETER_NOT_FOUND: u64 = status(-9870);
const EVENT_TIMED_OUT: u64 = status(-9875);
const CONTROL: u32 = fourcc(b"cntl");
const INITIALIZE: u32 = 1000;
const DISPOSE: u32 = 1001;

const fn status(value: i32) -> u64 {
    value as u32 as u64
}

const fn fourcc(value: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*value)
}

#[derive(Clone, Copy)]
pub(super) enum CarbonCall {
    DisposeControl,
    ThemeCursor,
    RunEventLoop,
    ReceiveEvent,
    WindowCollapsed,
    WindowVisible,
    SyncContext,
    GrayRegion,
    RegionBounds,
    WindowBounds,
    WindowPort,
    PortBounds,
    SwapPort,
    BeginContext,
    EndContext,
    Mouse,
    Buttons,
    Modifiers,
    RegisterClass,
    UnregisterClass,
    NewUpp,
    DisposeUpp,
    CreateControl,
    EventClass,
    EventKind,
    GetEventParameter,
    SetEventParameter,
    WindowTarget,
    ControlTarget,
    InstallHandler,
    RemoveHandler,
    ControlDrag,
    WindowDrag,
    WindowAttributes,
    Root,
    FindById,
    AddSubview,
    GetSuperview,
    RemoveFromSuperview,
    SetFrame,
    GetFrame,
    GetBounds,
    SetVisible,
    SetNeedsDisplay,
    InstallReceive,
    InstallTracking,
    RemoveReceive,
    RemoveTracking,
    Gestalt,
}

impl CarbonCall {
    pub(super) fn from_symbol(name: &str, arch: Architecture) -> Option<Self> {
        if arch != Architecture::I386 {
            return None;
        }
        Some(match name {
            "_DisposeControl" => Self::DisposeControl,
            "_SetThemeCursor" => Self::ThemeCursor,
            "_RunCurrentEventLoop" => Self::RunEventLoop,
            "_ReceiveNextEvent" => Self::ReceiveEvent,
            "_IsWindowCollapsed" => Self::WindowCollapsed,
            "_IsWindowVisible" => Self::WindowVisible,
            "_SyncCGContextOriginWithPort" => Self::SyncContext,
            "_GetGrayRgn" => Self::GrayRegion,
            "_GetRegionBounds" => Self::RegionBounds,
            "_GetWindowBounds" => Self::WindowBounds,
            "_GetWindowPort" => Self::WindowPort,
            "_GetPortBounds" => Self::PortBounds,
            "_QDSwapPort" => Self::SwapPort,
            "_QDBeginCGContext" => Self::BeginContext,
            "_QDEndCGContext" => Self::EndContext,
            "_GetMouse" => Self::Mouse,
            "_GetCurrentButtonState" | "_GetCurrentEventButtonState" => Self::Buttons,
            "_GetCurrentKeyModifiers" => Self::Modifiers,
            "_RegisterToolboxObjectClass" => Self::RegisterClass,
            "_UnregisterToolboxObjectClass" => Self::UnregisterClass,
            "_NewEventHandlerUPP" | "_NewDragReceiveHandlerUPP" | "_NewDragTrackingHandlerUPP" => {
                Self::NewUpp
            }
            "_DisposeEventHandlerUPP"
            | "_DisposeDragReceiveHandlerUPP"
            | "_DisposeDragTrackingHandlerUPP" => Self::DisposeUpp,
            "_CreateCustomControl" => Self::CreateControl,
            "_GetEventClass" => Self::EventClass,
            "_GetEventKind" => Self::EventKind,
            "_GetEventParameter" => Self::GetEventParameter,
            "_SetEventParameter" => Self::SetEventParameter,
            "_GetWindowEventTarget" => Self::WindowTarget,
            "_GetControlEventTarget" => Self::ControlTarget,
            "_InstallEventHandler" => Self::InstallHandler,
            "_RemoveEventHandler" => Self::RemoveHandler,
            "_SetControlDragTrackingEnabled" => Self::ControlDrag,
            "_SetAutomaticControlDragTrackingEnabledForWindow" => Self::WindowDrag,
            "_GetWindowAttributes" => Self::WindowAttributes,
            "_HIViewGetRoot" => Self::Root,
            "_HIViewFindByID" => Self::FindById,
            "_HIViewAddSubview" => Self::AddSubview,
            "_HIViewGetSuperview" => Self::GetSuperview,
            "_HIViewRemoveFromSuperview" => Self::RemoveFromSuperview,
            "_HIViewSetFrame" => Self::SetFrame,
            "_HIViewGetFrame" => Self::GetFrame,
            "_HIViewGetBounds" => Self::GetBounds,
            "_HIViewSetVisible" => Self::SetVisible,
            "_HIViewSetNeedsDisplay" => Self::SetNeedsDisplay,
            "_InstallReceiveHandler" => Self::InstallReceive,
            "_InstallTrackingHandler" => Self::InstallTracking,
            "_RemoveReceiveHandler" => Self::RemoveReceive,
            "_RemoveTrackingHandler" => Self::RemoveTracking,
            "_Gestalt" => Self::Gestalt,
            _ => return None,
        })
    }
}

type Callback = (u64, [u64; 3]);
type EventType = (u32, u32);
type Parameters = BTreeMap<u32, (u32, Vec<u8>)>;

pub(super) enum CarbonResult {
    Immediate(u64),
    Call { address: u64, args: [u64; 3] },
    QuickDrawBegin { context: u64, output: u64 },
    QuickDrawEnd { context: u64, output: u64 },
}

struct Class {
    identifier: String,
    base: u64,
    events: Vec<EventType>,
    handler: u64,
    data: u64,
}

struct Control {
    class: u64,
    parent: u64,
    frame: [f32; 4],
    visible: bool,
    needs_display: bool,
    drag_tracking: bool,
    features: u32,
}

impl Control {
    fn new(class: u64, parent: u64, frame: [f32; 4]) -> Self {
        Self {
            class,
            parent,
            frame,
            visible: true,
            needs_display: true,
            drag_tracking: false,
            features: 0,
        }
    }
}

struct Event {
    event_type: EventType,
    parameters: Parameters,
}

struct Handler {
    target: u64,
    _callback: u64,
    _events: Vec<EventType>,
    _data: u64,
}

struct Surface {
    context: u64,
    width: u16,
    height: u16,
}

enum Pending {
    Create {
        control: u64,
        event: u64,
        output: u64,
    },
    Dispose {
        controls: Vec<u64>,
        events: Vec<(u64, Callback)>,
        next: usize,
    },
}

pub(super) struct Carbon {
    window: u64,
    port: u64,
    gray: u64,
    root: u64,
    content: u64,
    current_port: u64,
    tokens: Range<u64>,
    event_tokens: Range<u64>,
    next_event: u64,
    executable: Vec<Range<u64>>,
    constant_string_class: Option<u64>,
    classes: BTreeMap<u64, Class>,
    controls: BTreeMap<u64, Control>,
    events: BTreeMap<u64, Event>,
    targets: BTreeMap<u64, u64>,
    handlers: BTreeMap<u64, Handler>,
    pending: BTreeMap<u64, Pending>,
    window_drag_tracking: bool,
    drag_handlers: BTreeMap<(bool, u64, u64), u64>,
    surface: Option<Surface>,
    cursor: u64,
}

impl Carbon {
    pub(super) fn new(
        handles: Range<u64>,
        executable: Vec<Range<u64>>,
        constant_string_class: Option<u64>,
    ) -> Result<Self, String> {
        let start = handles.start;
        // Event tokens are reusable on each frame. Other guest-visible
        // identities are never reused within this worker.
        let event_start = handles.end.saturating_sub(MAX_RECORDS as u64 * STRIDE);
        if start == 0
            || !start.is_multiple_of(STRIDE)
            || handles.end.checked_sub(start) != Some(CARBON_HANDLE_BYTES)
            || handles.end > u64::from(u32::MAX) + 1
        {
            return Err("Invalid guest Carbon token reservation".into());
        }
        let [window, port, gray, root, content] =
            std::array::from_fn(|i| start + i as u64 * STRIDE);
        Ok(Self {
            window,
            port,
            gray,
            root,
            content,
            current_port: port,
            tokens: start + 5 * STRIDE..event_start,
            event_tokens: event_start..handles.end,
            next_event: event_start,
            executable,
            constant_string_class,
            classes: BTreeMap::new(),
            controls: BTreeMap::from([
                (root, Control::new(0, 0, [0., 0., 1., 1.])),
                (content, Control::new(0, root, [0., 0., 1., 1.])),
            ]),
            events: BTreeMap::new(),
            targets: BTreeMap::new(),
            handlers: BTreeMap::new(),
            pending: BTreeMap::new(),
            window_drag_tracking: false,
            drag_handlers: BTreeMap::new(),
            surface: None,
            cursor: 0,
        })
    }

    pub(super) fn window(&self) -> u64 {
        self.window
    }

    pub(super) fn set_surface(
        &mut self,
        context: u64,
        width: u16,
        height: u16,
    ) -> Result<(), String> {
        if context == 0
            || context > u32::MAX as u64
            || !(1..=4096).contains(&width)
            || !(1..=4096).contains(&height)
        {
            return Err("Invalid i386 Carbon surface".into());
        }
        self.surface = Some(Surface {
            context,
            width,
            height,
        });
        Ok(())
    }

    pub(super) fn begin_draw(&mut self) -> Result<(u64, u64, [u64; 3]), String> {
        let context = self
            .surface
            .as_ref()
            .ok_or("No i386 Carbon drawing surface")?
            .context;
        let mut controls = self
            .controls
            .iter()
            .filter(|(_, view)| view.visible && view.class != 0);
        let (&control, view) = controls.next().ok_or("No i386 Carbon drawable control")?;
        if controls.next().is_some() {
            return Err("Multiple i386 Carbon drawable controls are unsupported".into());
        }
        let class = self
            .classes
            .get(&view.class)
            .ok_or("Unknown i386 Carbon drawable class")?;
        let (handler, data) = (class.handler, class.data);
        let event = self.new_event(
            (CONTROL, 4),
            BTreeMap::from([
                (
                    fourcc(b"----"),
                    (fourcc(b"ctrl"), (control as u32).to_le_bytes().to_vec()),
                ),
                (
                    fourcc(b"cprt"),
                    (fourcc(b"cprt"), 0i16.to_le_bytes().to_vec()),
                ),
                (
                    fourcc(b"cntx"),
                    (fourcc(b"cntx"), (context as u32).to_le_bytes().to_vec()),
                ),
            ]),
        )?;
        Ok((event, handler, [0, event, data]))
    }

    pub(super) fn finish_draw(
        &mut self,
        event: u64,
        result: Result<u64, String>,
    ) -> Result<(), String> {
        if self.events.remove(&event).is_none() {
            return Err("Unknown completed i386 Carbon draw event".into());
        }
        let result = result? as u32 as u64;
        if matches!(result, 0 | EVENT_NOT_HANDLED) {
            Ok(())
        } else {
            Err(format!(
                "i386 Carbon draw returned status {}",
                result as i32
            ))
        }
    }

    fn token(&mut self) -> Result<u64, String> {
        let current = self.tokens.start;
        self.tokens.start = current
            .checked_add(STRIDE)
            .filter(|&end| end <= self.tokens.end)
            .ok_or("i386 Carbon guest token range exhausted")?;
        Ok(current)
    }

    fn new_event(&mut self, event_type: EventType, parameters: Parameters) -> Result<u64, String> {
        if self.events.len() >= MAX_RECORDS {
            return Err("i386 Carbon event limit exceeded".into());
        }
        loop {
            let token = self.next_event;
            self.next_event += STRIDE;
            if self.next_event >= self.event_tokens.end {
                self.next_event = self.event_tokens.start;
            }
            if let std::collections::btree_map::Entry::Vacant(entry) = self.events.entry(token) {
                entry.insert(Event {
                    event_type,
                    parameters,
                });
                return Ok(token);
            }
        }
    }

    fn callback(&self, address: u64) -> Result<(), String> {
        if self.executable.iter().any(|range| range.contains(&address)) {
            Ok(())
        } else {
            Err("Carbon callback does not address executable guest code".into())
        }
    }

    fn target(&mut self, owner: u64) -> Result<u64, String> {
        if let Some((&token, _)) = self.targets.iter().find(|&(_, &item)| item == owner) {
            return Ok(token);
        }
        if self.targets.len() >= MAX_RECORDS {
            return Err("i386 Carbon event target limit exceeded".into());
        }
        let token = self.token()?;
        self.targets.insert(token, owner);
        Ok(token)
    }

    fn complete_create(
        &mut self,
        guest: &mut Guest,
        control: u64,
        event: u64,
        output: u64,
        result: u64,
    ) -> Result<CarbonResult, String> {
        let event = self
            .events
            .remove(&event)
            .ok_or("Unknown i386 Carbon initializer event")?;
        if !matches!(result as u32 as u64, 0 | EVENT_NOT_HANDLED) {
            self.controls.remove(&control);
            return Ok(CarbonResult::Immediate(result));
        }
        if let Some((kind, features)) = event.parameters.get(&fourcc(b"cftr")) {
            if *kind != fourcc(b"magn") || features.len() != 4 {
                return Err("Invalid i386 Carbon control features".into());
            }
            self.controls
                .get_mut(&control)
                .ok_or("Unknown initialized Carbon control")?
                .features = u32::from_le_bytes(features.as_slice().try_into().unwrap());
        }
        write_word(guest, output, control)?;
        Ok(CarbonResult::Immediate(0))
    }

    fn complete_dispose(&mut self, controls: &[u64]) {
        self.handlers.retain(|_, handler| {
            self.targets
                .get(&handler.target)
                .is_some_and(|owner| !controls.contains(owner))
        });
        self.targets.retain(|_, owner| !controls.contains(owner));
        for control in controls {
            self.controls.remove(control);
        }
    }

    fn continuation(
        &mut self,
        guest: &mut Guest,
        key: u64,
        result: u64,
    ) -> Result<CarbonResult, String> {
        let operation = self
            .pending
            .remove(&key)
            .ok_or("Unknown i386 Carbon continuation")?;
        match operation {
            Pending::Create {
                control,
                event,
                output,
            } => self.complete_create(guest, control, event, output, result),
            Pending::Dispose {
                controls,
                events,
                next,
            } => {
                self.events.remove(&events[next - 1].0);
                if let Some(&(_, (address, args))) = events.get(next) {
                    self.pending.insert(
                        key,
                        Pending::Dispose {
                            controls,
                            events,
                            next: next + 1,
                        },
                    );
                    Ok(CarbonResult::Call { address, args })
                } else {
                    self.complete_dispose(&controls);
                    Ok(CarbonResult::Immediate(0))
                }
            }
        }
    }

    fn create_control(
        &mut self,
        guest: &mut Guest,
        args: [u64; 6],
        key: u64,
    ) -> Result<CarbonResult, String> {
        let [owner, bounds, definition, collection, output, _] = args;
        if owner != 0 {
            return Err("An owning window for an i386 Carbon control is unsupported".into());
        }
        if output == 0 {
            return Ok(CarbonResult::Immediate(PARAM_ERR));
        }
        let definition = read_fixed::<8>(guest, definition)?;
        let kind = u32::from_le_bytes(definition[..4].try_into().unwrap());
        let class = u64::from(u32::from_le_bytes(definition[4..].try_into().unwrap()));
        if kind != 1 || self.controls.len() >= MAX_RECORDS {
            return Err("Unsupported i386 Carbon control definition or count".into());
        }
        let record = self
            .classes
            .get(&class)
            .ok_or("Unknown i386 Carbon control class")?;
        let initializer = record
            .events
            .contains(&(CONTROL, INITIALIZE))
            .then_some((record.handler, record.data));
        let rect = read_fixed::<8>(guest, bounds)?;
        let [top, left, bottom, right]: [f32; 4] = std::array::from_fn(|i| {
            i16::from_le_bytes(rect[i * 2..i * 2 + 2].try_into().unwrap()) as f32
        });
        if bottom < top || right < left {
            return Err("Inverted i386 Carbon control bounds".into());
        }
        let control = self.token()?;
        self.controls.insert(
            control,
            Control::new(class, 0, [left, top, right - left, bottom - top]),
        );
        let event = self.new_event(
            (CONTROL, INITIALIZE),
            BTreeMap::from([
                (
                    fourcc(b"----"),
                    (fourcc(b"ctrl"), (control as u32).to_le_bytes().to_vec()),
                ),
                (
                    fourcc(b"icol"),
                    (fourcc(b"cltn"), (collection as u32).to_le_bytes().to_vec()),
                ),
            ]),
        )?;
        write_word(guest, output, 0)?;
        if let Some((address, data)) = initializer {
            self.pending.insert(
                key,
                Pending::Create {
                    control,
                    event,
                    output,
                },
            );
            Ok(CarbonResult::Call {
                address,
                args: [0, event, data],
            })
        } else {
            self.complete_create(guest, control, event, output, 0)
        }
    }

    fn dispose_control(&mut self, control: u64, key: u64) -> Result<CarbonResult, String> {
        if !self.controls.contains_key(&control) || [self.root, self.content].contains(&control) {
            return Err("Invalid i386 Carbon control disposal".into());
        }
        let mut controls = vec![control];
        let mut cursor = 0;
        while let Some(&parent) = controls.get(cursor) {
            controls.extend(
                self.controls
                    .iter()
                    .filter_map(|(&child, view)| (view.parent == parent).then_some(child)),
            );
            cursor += 1;
        }
        controls.reverse();
        let callbacks: Vec<_> = controls
            .iter()
            .filter_map(|&control| {
                let class = self.classes.get(&self.controls[&control].class)?;
                class.events.contains(&(CONTROL, DISPOSE)).then_some((
                    control,
                    class.handler,
                    class.data,
                ))
            })
            .collect();
        let mut events = Vec::with_capacity(callbacks.len());
        for (control, handler, data) in callbacks {
            let event = self.new_event(
                (CONTROL, DISPOSE),
                BTreeMap::from([(
                    fourcc(b"----"),
                    (fourcc(b"ctrl"), (control as u32).to_le_bytes().to_vec()),
                )]),
            )?;
            events.push((event, (handler, [0, event, data])));
        }
        if let Some(&(_, (address, args))) = events.first() {
            self.pending.insert(
                key,
                Pending::Dispose {
                    controls,
                    events,
                    next: 1,
                },
            );
            Ok(CarbonResult::Call { address, args })
        } else {
            self.complete_dispose(&controls);
            Ok(CarbonResult::Immediate(0))
        }
    }

    fn register_class(&mut self, guest: &mut Guest, call: GateCall) -> Result<u64, String> {
        let [identifier, base, count, events, handler, data] = call.args;
        let output = seventh_arg(guest, &call)?;
        if output == 0 || handler == 0 {
            return Ok(PARAM_ERR);
        }
        if self.classes.len() >= MAX_RECORDS || (base != 0 && !self.classes.contains_key(&base)) {
            return Err("Invalid i386 Carbon class count or base".into());
        }
        self.callback(handler)?;
        let identifier = self.constant_string(guest, identifier)?;
        if self
            .classes
            .values()
            .any(|class| class.identifier == identifier)
        {
            return Err("Duplicate i386 Carbon class registration".into());
        }
        let events = read_types(guest, count, events)?;
        let token = self.token()?;
        write_word(guest, output, token)?;
        self.classes.insert(
            token,
            Class {
                identifier,
                base,
                events,
                handler,
                data,
            },
        );
        Ok(0)
    }

    fn constant_string(&self, guest: &Guest, pointer: u64) -> Result<String, String> {
        let data = read_fixed::<16>(guest, pointer)?;
        let word = |offset| u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap());
        let (isa, flags, start, length) = (word(0), word(4), u64::from(word(8)), word(12) as usize);
        if self.constant_string_class != Some(u64::from(isa))
            || !(1..=MAX_CLASS_NAME).contains(&length)
        {
            return Err("Invalid i386 Carbon class name literal".into());
        }
        match flags {
            0x7c8 => {
                let mut bytes = vec![0; length];
                guest.read(start, &mut bytes)?;
                if !bytes.is_ascii() {
                    return Err("Invalid ASCII Carbon class name".into());
                }
                String::from_utf8(bytes).map_err(|e| e.to_string())
            }
            0x7d0 => {
                let mut bytes = vec![0; length * 2];
                guest.read(start, &mut bytes)?;
                let words: Vec<_> = bytes
                    .chunks_exact(2)
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                    .collect();
                String::from_utf16(&words).map_err(|e| e.to_string())
            }
            _ => Err("Unsupported i386 Carbon class name encoding".into()),
        }
    }

    fn event_parameter(
        &mut self,
        guest: &mut Guest,
        routine: CarbonCall,
        call: GateCall,
    ) -> Result<u64, String> {
        let [event, key, kind, d, e, f] = call.args;
        let (key, kind) = (key as u32, kind as u32);
        let record = self.events.get(&event).ok_or("Unknown i386 Carbon event")?;
        if matches!(routine, CarbonCall::SetEventParameter) {
            let size = d as usize;
            let previous = record
                .parameters
                .get(&key)
                .map_or(0, |(_, value)| value.len());
            let aggregate: usize = self
                .events
                .values()
                .flat_map(|event| event.parameters.values())
                .map(|(_, bytes)| bytes.len())
                .sum();
            if size > MAX_PARAMETER_BYTES
                || aggregate - previous + size > MAX_PARAMETER_TOTAL
                || (previous == 0 && record.parameters.len() >= MAX_RECORDS)
            {
                return Err("i386 Carbon event parameter capacity exceeded".into());
            }
            let mut bytes = vec![0; size];
            if !bytes.is_empty() {
                guest.read(e, &mut bytes)?;
            }
            self.events
                .get_mut(&event)
                .expect("existing event")
                .parameters
                .insert(key, (kind, bytes));
            return Ok(0);
        }
        let Some((actual, bytes)) = record.parameters.get(&key) else {
            return Ok(EVENT_PARAMETER_NOT_FOUND);
        };
        if ![0, fourcc(b"****"), *actual].contains(&kind) {
            return Err("Unsupported i386 Carbon event parameter coercion".into());
        }
        if d != 0 {
            write_word(guest, d, u64::from(*actual))?;
        }
        if f != 0 {
            write_word(guest, f, bytes.len() as u64)?;
        }
        let output = seventh_arg(guest, &call)?;
        if output != 0 {
            if e < bytes.len() as u64 {
                return Ok(PARAM_ERR);
            }
            if !bytes.is_empty() {
                guest.write(output, bytes)?;
            }
        }
        Ok(0)
    }

    fn view(
        &mut self,
        guest: &mut Guest,
        routine: CarbonCall,
        a: u64,
        b: u64,
    ) -> Result<u64, String> {
        let Some(control) = self.controls.get(&a) else {
            return Ok(PARAM_ERR);
        };
        match routine {
            CarbonCall::AddSubview => {
                if !self.controls.contains_key(&b) || [self.root, self.content].contains(&b) {
                    return Ok(PARAM_ERR);
                }
                let mut ancestor = a;
                while ancestor != 0 {
                    if ancestor == b {
                        return Ok(PARAM_ERR);
                    }
                    ancestor = self.controls[&ancestor].parent;
                }
                self.controls.get_mut(&b).expect("existing child").parent = a;
            }
            CarbonCall::RemoveFromSuperview => {
                if [self.root, self.content].contains(&a) {
                    return Ok(PARAM_ERR);
                }
                self.controls.get_mut(&a).expect("existing child").parent = 0;
            }
            CarbonCall::GetSuperview => return Ok(control.parent),
            CarbonCall::SetFrame => {
                let bits = read_fixed::<16>(guest, b)?;
                let frame: [f32; 4] = std::array::from_fn(|i| {
                    f32::from_le_bytes(bits[i * 4..i * 4 + 4].try_into().unwrap())
                });
                if frame
                    .iter()
                    .any(|value| !value.is_finite() || value.abs() > 65_536.)
                    || frame[2] < 0.
                    || frame[3] < 0.
                {
                    return Ok(PARAM_ERR);
                }
                self.controls.get_mut(&a).expect("existing control").frame = frame;
            }
            CarbonCall::GetFrame | CarbonCall::GetBounds => {
                let [x, y, w, h] = control.frame;
                let frame = if matches!(routine, CarbonCall::GetBounds) {
                    [0., 0., w, h]
                } else {
                    [x, y, w, h]
                };
                let mut bytes = [0; 16];
                for (slot, value) in bytes.chunks_exact_mut(4).zip(frame) {
                    slot.copy_from_slice(&value.to_le_bytes());
                }
                guest.write(b, &bytes)?;
            }
            CarbonCall::SetVisible => {
                self.controls.get_mut(&a).expect("existing control").visible = b as u8 != 0
            }
            CarbonCall::SetNeedsDisplay => {
                self.controls
                    .get_mut(&a)
                    .expect("existing control")
                    .needs_display = b as u8 != 0
            }
            CarbonCall::ControlDrag => {
                self.controls
                    .get_mut(&a)
                    .expect("existing control")
                    .drag_tracking = b as u8 != 0
            }
            _ => return Err("Invalid i386 Carbon view call".into()),
        }
        Ok(0)
    }

    fn drag(
        &mut self,
        routine: CarbonCall,
        callback: u64,
        window: u64,
        data: u64,
    ) -> Result<u64, String> {
        let receive = matches!(
            routine,
            CarbonCall::InstallReceive | CarbonCall::RemoveReceive
        );
        if callback == 0 || (window != 0 && window != self.window) {
            return Ok(PARAM_ERR);
        }
        let key = (receive, window, callback);
        if matches!(
            routine,
            CarbonCall::InstallReceive | CarbonCall::InstallTracking
        ) {
            if self.drag_handlers.len() >= MAX_RECORDS {
                return Err("i386 Carbon drag handler limit exceeded".into());
            }
            self.callback(callback)?;
            self.drag_handlers.insert(key, data);
        } else if self.drag_handlers.remove(&key).is_none() {
            return Ok(PARAM_ERR);
        }
        Ok(0)
    }

    pub(super) fn invoke(
        &mut self,
        guest: &mut Guest,
        routine: CarbonCall,
        call: GateCall,
        callback_result: Option<u64>,
    ) -> Result<CarbonResult, String> {
        let [a, b, c, d, e, f] = call.args;
        if let Some(result) = callback_result {
            return self.continuation(guest, call.caller_stack, result);
        }
        use CarbonCall::*;
        let result = match routine {
            CreateControl => return self.create_control(guest, call.args, call.caller_stack),
            DisposeControl => return self.dispose_control(a, call.caller_stack),
            RegisterClass => self.register_class(guest, call)?,
            UnregisterClass => {
                if self.classes.values().any(|class| class.base == a)
                    || self.controls.values().any(|control| control.class == a)
                    || self.classes.remove(&a).is_none()
                {
                    PARAM_ERR
                } else {
                    0
                }
            }
            EventClass | EventKind => {
                let event = self.events.get(&a).ok_or("Unknown i386 Carbon event")?;
                u64::from(if matches!(routine, EventClass) {
                    event.event_type.0
                } else {
                    event.event_type.1
                })
            }
            GetEventParameter | SetEventParameter => self.event_parameter(guest, routine, call)?,
            WindowTarget | ControlTarget => {
                if (matches!(routine, WindowTarget) && a != self.window)
                    || (matches!(routine, ControlTarget) && !self.controls.contains_key(&a))
                {
                    return Err("Unknown i386 Carbon event target owner".into());
                }
                self.target(a)?
            }
            InstallHandler => {
                if !self.targets.contains_key(&a) || b == 0 {
                    return Ok(CarbonResult::Immediate(PARAM_ERR));
                }
                if self.handlers.len() >= MAX_RECORDS {
                    return Err("i386 Carbon event handler limit exceeded".into());
                }
                self.callback(b)?;
                let events = read_types(guest, c, d)?;
                let token = self.token()?;
                self.handlers.insert(
                    token,
                    Handler {
                        target: a,
                        _callback: b,
                        _events: events,
                        _data: e,
                    },
                );
                if f != 0 {
                    write_word(guest, f, token)?;
                }
                0
            }
            RemoveHandler => {
                if self.handlers.remove(&a).is_some() {
                    0
                } else {
                    PARAM_ERR
                }
            }
            NewUpp | DisposeUpp => {
                self.callback(a)?;
                if matches!(routine, NewUpp) { a } else { 0 }
            }
            WindowAttributes => {
                if a != self.window || b == 0 {
                    PARAM_ERR
                } else {
                    write_word(guest, b, 1 << 19)?; // Composited Carbon window.
                    0
                }
            }
            Root | WindowVisible | WindowCollapsed | WindowPort => {
                if a != self.window {
                    return Err("Unknown i386 Carbon window".into());
                }
                match routine {
                    Root => self.root,
                    WindowVisible => 1,
                    WindowPort => self.port,
                    _ => 0,
                }
            }
            FindById => {
                if !self.controls.contains_key(&a) || d == 0 {
                    PARAM_ERR
                } else {
                    let found = [self.root, self.content].contains(&a)
                        && b == u64::from(fourcc(b"wind"))
                        && c == 1;
                    write_word(guest, d, if found { self.content } else { 0 })?;
                    if found { 0 } else { CONTROL_NOT_FOUND }
                }
            }
            AddSubview | GetSuperview | RemoveFromSuperview | SetFrame | GetFrame | GetBounds
            | SetVisible | SetNeedsDisplay | ControlDrag => self.view(guest, routine, a, b)?,
            WindowDrag => {
                if a != self.window {
                    PARAM_ERR
                } else {
                    self.window_drag_tracking = b as u8 != 0;
                    0
                }
            }
            InstallReceive | InstallTracking | RemoveReceive | RemoveTracking => {
                self.drag(routine, a, b, c)?
            }
            ThemeCursor => {
                if a > 127 {
                    PARAM_ERR
                } else {
                    self.cursor = a;
                    0
                }
            }
            RunEventLoop => {
                let seconds = f64::from_bits(a | (b << 32));
                if !seconds.is_finite() || !(0.0..=0.05).contains(&seconds) {
                    return Err("Unsupported i386 Carbon event loop wait".into());
                }
                std::thread::sleep(std::time::Duration::from_secs_f64(seconds));
                EVENT_TIMED_OUT
            }
            ReceiveEvent => {
                read_types(guest, a, b)?;
                if f64::from_bits(c | (d << 32)) != 0.0 {
                    return Err("Blocking i386 Carbon event receive is unsupported".into());
                }
                if f != 0 {
                    write_word(guest, f, 0)?;
                }
                EVENT_TIMED_OUT
            }
            Mouse => {
                guest.write(a, &[0; 4])?;
                0
            }
            Buttons | Modifiers => 0, // The initial offscreen editor has no active input gesture.
            GrayRegion => self.gray,
            RegionBounds => {
                if a != self.gray {
                    return Err("Unknown virtual Carbon region".into());
                }
                write_rect(guest, b, 4096, 4096)?;
                b
            }
            SwapPort => {
                if a != self.port {
                    return Err("Unsupported i386 QuickDraw port".into());
                }
                let previous = std::mem::replace(&mut self.current_port, a);
                if b != 0 {
                    write_word(guest, b, previous)?;
                }
                u64::from(previous != a)
            }
            WindowBounds => match &self.surface {
                Some(surface) if a == self.window && matches!(b, 32 | 33) => {
                    write_rect(guest, c, surface.width, surface.height)?;
                    0
                }
                _ => PARAM_ERR,
            },
            PortBounds | BeginContext | EndContext | SyncContext => {
                let surface = self
                    .surface
                    .as_ref()
                    .ok_or("No i386 Carbon drawing surface")?;
                if matches!(routine, SyncContext) {
                    if a != surface.context || b != self.port {
                        return Err("Unknown i386 QuickDraw context origin".into());
                    }
                    return Ok(CarbonResult::Immediate(0));
                }
                if a != self.port || b == 0 {
                    return Err("Unknown i386 QuickDraw drawing port".into());
                }
                if matches!(routine, BeginContext) {
                    return Ok(CarbonResult::QuickDrawBegin {
                        context: surface.context,
                        output: b,
                    });
                }
                if matches!(routine, EndContext) {
                    if u64::from(u32::from_le_bytes(read_fixed(guest, b)?)) != surface.context {
                        return Err("Mismatched i386 QuickDraw context".into());
                    }
                    return Ok(CarbonResult::QuickDrawEnd {
                        context: surface.context,
                        output: b,
                    });
                }
                write_rect(guest, b, surface.width, surface.height)?;
                b
            }
            Gestalt => {
                let version = match a as u32 {
                    value if value == fourcc(b"sysv") => 0x1060,
                    value if value == fourcc(b"sys1") => 10,
                    value if value == fourcc(b"sys2") => 6,
                    value if value == fourcc(b"sys3") => 0,
                    _ => return Ok(CarbonResult::Immediate(status(-5551))),
                };
                if b == 0 {
                    PARAM_ERR
                } else {
                    write_word(guest, b, version)?;
                    0
                }
            }
        };
        Ok(CarbonResult::Immediate(result))
    }
}

fn read_fixed<const N: usize>(guest: &Guest, address: u64) -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    guest.read(address, &mut bytes)?;
    Ok(bytes)
}

fn seventh_arg(guest: &Guest, call: &GateCall) -> Result<u64, String> {
    let pointer = call
        .caller_stack
        .checked_add(28)
        .ok_or("Invalid i386 Carbon argument address")?;
    Ok(u64::from(u32::from_le_bytes(read_fixed(guest, pointer)?)))
}

fn read_types(guest: &Guest, count: u64, address: u64) -> Result<Vec<EventType>, String> {
    if count > MAX_RECORDS as u64 {
        return Err("i386 Carbon event type filter exceeds its limit".into());
    }
    let mut bytes = vec![0; count as usize * 8];
    if !bytes.is_empty() {
        guest.read(address, &mut bytes)?;
    }
    Ok(bytes
        .chunks_exact(8)
        .map(|entry| {
            (
                u32::from_le_bytes(entry[..4].try_into().unwrap()),
                u32::from_le_bytes(entry[4..].try_into().unwrap()),
            )
        })
        .collect())
}

fn write_word(guest: &mut Guest, address: u64, value: u64) -> Result<(), String> {
    guest.write(address, &(value as u32).to_le_bytes())
}

fn write_rect(guest: &mut Guest, address: u64, w: u16, h: u16) -> Result<(), String> {
    let mut bytes = [0; 8];
    bytes[4..6].copy_from_slice(&h.to_le_bytes());
    bytes[6..].copy_from_slice(&w.to_le_bytes());
    guest.write(address, &bytes)
}
