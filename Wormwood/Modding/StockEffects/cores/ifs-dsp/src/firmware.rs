//! Fixed-size colour routing between the existing colour transforms and PCM.
//!
//! Modules run in numbered order. An earlier module is available immediately;
//! self and forward references read its preceding frame. Feedback always reads
//! the preceding frame, so no patch can create an unbounded evaluation loop.

use crate::color_encoding::ico_channel;

pub const SOURCE_LABELS: [&str; 10] = [
    "Circuit A", "Circuit B", "Input L", "Input R", "Previous out L",
    "Previous out R", "Module 1", "Module 2", "Module 3", "Module 4",
];
pub const OP_LABELS: [&str; 9] = [
    "Pass", "Invert", "Average", "Add wrap", "Subtract wrap", "Multiply",
    "Swap R/B", "Rotate RGB", "Icosik fold",
];
pub const FEEDBACK_LABELS: [&str; 9] = [
    "Native", "Input L", "Input R", "Out L", "Out R", "Module 1",
    "Module 2", "Module 3", "Module 4",
];
pub const KNOB_LABELS: [&str; 7] = [
    "Circuit rate", "Feedback", "Colour", "Phase twist", "Input influence",
    "Dry/wet", "Output",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Node {
    pub op: u8,
    pub a: u8,
    pub b: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FirmwareConfig {
    pub nodes: [Node; 4],
    pub outputs: [u8; 2],
    pub feedback: u8,
    /// For each target parameter, the physical knob that supplies its value.
    pub knobs: [u8; 7],
}

impl Default for FirmwareConfig {
    fn default() -> Self {
        Self {
            nodes: [
                Node { op: 0, a: 0, b: 1 }, Node { op: 0, a: 1, b: 0 },
                Node { op: 0, a: 0, b: 1 }, Node { op: 0, a: 1, b: 0 },
            ],
            outputs: [0, 1], feedback: 0, knobs: [0, 1, 2, 3, 4, 5, 6],
        }
    }
}

impl FirmwareConfig {
    pub fn validated(mut self) -> Self {
        for node in &mut self.nodes {
            node.op = node.op.min(8);
            node.a = node.a.min(9);
            node.b = node.b.min(9);
        }
        self.outputs = self.outputs.map(|v| v.min(9));
        self.feedback = self.feedback.min(8);
        self.knobs = self.knobs.map(|v| v.min(6));
        self
    }

    pub fn is_bent(&self) -> bool { self.validated() != Self::default() }

    pub fn map_normalized(&self, physical: [f64; 7]) -> [f64; 7] {
        let config = self.validated();
        std::array::from_fn(|target| unit(physical[usize::from(config.knobs[target])]))
    }

    fn native_routing(&self) -> bool {
        let default = Self::default();
        self.nodes == default.nodes && self.outputs == default.outputs
            && self.feedback == default.feedback
    }
}

#[derive(Clone, Debug)]
pub struct Firmware {
    config: FirmwareConfig,
    nodes: [[f64; 3]; 4],
    inputs: [[f64; 3]; 2],
    outputs: [[f64; 3]; 2],
    ready: bool,
}

impl Default for Firmware {
    fn default() -> Self { Self::new(FirmwareConfig::default()) }
}

impl Firmware {
    pub fn new(config: FirmwareConfig) -> Self {
        Self { config: config.validated(), nodes: [[0.0; 3]; 4],
            inputs: [[0.0; 3]; 2], outputs: [[0.0; 3]; 2], ready: false }
    }

    pub fn set_config(&mut self, config: FirmwareConfig) { self.config = config.validated(); }
    pub fn config(&self) -> FirmwareConfig { self.config }
    pub fn reset(&mut self) { *self = Self::new(self.config); }

    /// Direct outputs retain the existing PCM path, including its mode fades.
    pub fn output_is_direct(&self) -> bool { self.config.outputs == [0, 1] }

    pub fn colors(&self, ordinary: [f64; 6]) -> [f64; 6] {
        if self.output_is_direct() || !self.ready { ordinary } else { join(self.outputs) }
    }

    /// Called before the next circuit step; these values never read this frame.
    /// Colours already passed through their selected encoding and are not
    /// folded a second time by the receiving circuit's Icosik mode.
    pub fn feedback_color(&self) -> Option<[f64; 3]> {
        let color = match self.config.feedback {
            0 => return None,
            1..=2 => self.inputs[usize::from(self.config.feedback - 1)],
            3..=4 => self.outputs[usize::from(self.config.feedback - 3)],
            value => self.nodes[usize::from(value - 5)],
        };
        Some(color.map(unit))
    }

    pub fn process(&mut self, colors: [f64; 6], input: [f32; 2]) -> [f64; 6] {
        let inputs = input.map(input_color);
        // Exact native bypass: no rounding, clipping or extra colour transform.
        // The histories still follow the signal so a later edit has valid taps.
        if self.config.native_routing() {
            self.inputs = inputs;
            self.outputs = split(colors);
            self.nodes = [self.outputs[0], self.outputs[1], self.outputs[0], self.outputs[1]];
            self.ready = true;
            return colors;
        }
        let circuits = split(colors.map(unit));
        let previous_nodes = self.nodes;
        let previous_outputs = self.outputs;
        let mut nodes = [[0.0; 3]; 4];
        for index in 0..4 {
            let node = self.config.nodes[index];
            let a = source(node.a, index, circuits, inputs, previous_outputs, nodes, previous_nodes);
            let b = source(node.b, index, circuits, inputs, previous_outputs, nodes, previous_nodes);
            nodes[index] = operation(node.op, a, b);
        }
        let outputs = self.config.outputs.map(|id| {
            source(id, 4, circuits, inputs, previous_outputs, nodes, previous_nodes)
        });
        self.inputs = inputs;
        self.nodes = nodes;
        self.outputs = outputs;
        self.ready = true;
        join(outputs)
    }
}

fn unit(value: f64) -> f64 { if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 } }
fn byte(value: f64) -> u8 { (unit(value) * 255.0 + 0.5).floor() as u8 }
fn split(c: [f64; 6]) -> [[f64; 3]; 2] { [[c[0], c[1], c[2]], [c[3], c[4], c[5]]] }
fn join(c: [[f64; 3]; 2]) -> [f64; 6] { [c[0][0], c[0][1], c[0][2], c[1][0], c[1][1], c[1][2]] }
fn input_color(input: f32) -> [f64; 3] {
    let input = if input.is_finite() { f64::from(input).clamp(-1.0, 1.0) } else { 0.0 };
    let code = ((input * 8_388_608.0 + 0.5).floor().clamp(-8_388_608.0, 8_388_607.0)
        + 8_388_608.0) as u32;
    [(code >> 16) as u8, (code >> 8) as u8, code as u8].map(|v| f64::from(v) / 255.0)
}
fn source(id: u8, computed: usize, circuits: [[f64; 3]; 2], inputs: [[f64; 3]; 2],
    outputs: [[f64; 3]; 2], nodes: [[f64; 3]; 4], previous: [[f64; 3]; 4]) -> [f64; 3] {
    match id {
        0..=1 => circuits[usize::from(id)],
        2..=3 => inputs[usize::from(id - 2)],
        4..=5 => outputs[usize::from(id - 4)].map(unit),
        value => {
            let index = usize::from(value - 6);
            if index < computed { nodes[index] } else { previous[index].map(unit) }
        }
    }
}
fn operation(op: u8, a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    match op {
        1 => a.map(|v| 1.0 - v),
        2 => std::array::from_fn(|i| (a[i] + b[i]) * 0.5),
        // These are literal 8-bit RGB wraps, with modulus 256 rather than 255.
        3 => std::array::from_fn(|i| f64::from(byte(a[i]).wrapping_add(byte(b[i]))) / 255.0),
        4 => std::array::from_fn(|i| f64::from(byte(a[i]).wrapping_sub(byte(b[i]))) / 255.0),
        5 => std::array::from_fn(|i| a[i] * b[i]),
        6 => [a[2], a[1], a[0]],
        7 => [a[1], a[2], a[0]],
        8 => a.map(|v| f64::from(ico_channel(byte(v))) / 255.0),
        _ => a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_is_exact_and_knobs_are_target_to_physical() {
        let mut firmware = Firmware::default();
        let colors = [0.00012345, 0.123456789, 0.4, 0.5, 0.99, 1.0];
        assert_eq!(firmware.process(colors, [0.1, -0.1]), colors);
        assert_eq!(firmware.feedback_color(), None);
        let mut config = FirmwareConfig::default();
        assert!(!config.is_bent());
        config.knobs.swap(0, 6);
        assert!(config.is_bent());
        assert_eq!(config.map_normalized([0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7]),
            [0.7, 0.2, 0.3, 0.4, 0.5, 0.6, 0.1]);
    }
    #[test]
    fn ordered_modules_forward_self_and_previous_outputs_are_delayed() {
        let mut config = FirmwareConfig::default();
        config.nodes = [Node { op: 0, a: 9, b: 0 }, Node { op: 1, a: 0, b: 0 },
            Node { op: 0, a: 7, b: 0 }, Node { op: 0, a: 8, b: 0 }];
        config.outputs = [6, 9];
        let mut firmware = Firmware::new(config);
        let a = [0.2, 0.4, 0.8, 0.0, 0.0, 0.0];
        assert_eq!(firmware.process(a, [0.0; 2]), [0.0, 0.0, 0.0, 0.8, 0.6, 0.19999999999999996]);
        assert_eq!(firmware.process([0.0; 6], [0.0; 2]), [0.8, 0.6, 0.19999999999999996, 1.0, 1.0, 1.0]);
        config.nodes[0] = Node { op: 1, a: 6, b: 0 };
        config.outputs = [6, 4];
        firmware = Firmware::new(config);
        assert_eq!(firmware.process(a, [0.0; 2]), [1.0, 1.0, 1.0, 0.0, 0.0, 0.0]);
        assert_eq!(firmware.process(a, [0.0; 2]), [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
    }
    #[test]
    fn feedback_is_previous_frame_and_reset_keeps_patch() {
        let mut config = FirmwareConfig::default();
        config.feedback = 5;
        config.nodes[0] = Node { op: 1, a: 0, b: 0 };
        let mut firmware = Firmware::new(config);
        assert_eq!(firmware.feedback_color(), Some([0.0; 3]));
        firmware.process([0.25; 6], [0.0; 2]);
        assert_eq!(firmware.feedback_color(), Some([0.75; 3]));
        firmware.reset();
        assert_eq!(firmware.config(), config);
        assert_eq!(firmware.feedback_color(), Some([0.0; 3]));
    }
    #[test]
    fn wrap_and_icosik_are_literal_byte_operations_and_custom_graphs_are_finite() {
        assert_eq!(operation(3, [1.0; 3], [1.0 / 255.0; 3]), [0.0; 3]);
        assert_eq!(operation(4, [0.0; 3], [1.0 / 255.0; 3]), [1.0; 3]);
        assert_eq!(operation(8, [1.0; 3], [0.0; 3]), [165.0 / 255.0; 3]);
        for op in 0..=8 {
            let mut config = FirmwareConfig::default();
            config.nodes[0] = Node { op, a: 0, b: 1 };
            config.outputs = [6, 2];
            let mut firmware = Firmware::new(config);
            let out = firmware.process([f64::NAN, f64::INFINITY, -4.0, 5.0, 0.5, 1.0], [f32::NAN, f32::INFINITY]);
            assert!(out.into_iter().all(|v| v.is_finite() && (0.0..=1.0).contains(&v)));
        }
        let config = FirmwareConfig { nodes: [Node { op: 255, a: 255, b: 255 }; 4], outputs: [255; 2], feedback: 255, knobs: [255; 7] }.validated();
        let mut firmware = Firmware::new(config);
        firmware.process([0.5; 6], [1.0; 2]);
        assert!(firmware.feedback_color().unwrap().iter().all(|v| v.is_finite()));
        assert_eq!(config.map_normalized([f64::NAN; 7]), [0.0; 7]);
    }
}
