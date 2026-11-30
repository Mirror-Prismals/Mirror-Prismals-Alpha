"""Native, matching-bitness Windows VST2 session for the isolated worker."""
import base64
import ctypes as c
import hashlib
import math
import os
from pathlib import Path
import struct

MAX_STATE = 4 * 1024 * 1024
MAX_EVENTS = 1024

class Effect(c.Structure):
    pass

EffectPtr = c.POINTER(Effect)
FloatChannels = c.POINTER(c.POINTER(c.c_float))
Dispatch = c.CFUNCTYPE(c.c_ssize_t, EffectPtr, c.c_int32, c.c_int32,
                      c.c_ssize_t, c.c_void_p, c.c_float)
Process = c.CFUNCTYPE(None, EffectPtr, FloatChannels, FloatChannels, c.c_int32)
Effect._fields_ = [
    ('magic', c.c_int32), ('dispatch', Dispatch), ('process', Process),
    ('set_parameter', c.c_void_p), ('get_parameter', c.c_void_p),
    ('programs', c.c_int32), ('parameters', c.c_int32), ('inputs', c.c_int32),
    ('outputs', c.c_int32), ('flags', c.c_int32), ('reserved1', c.c_ssize_t),
    ('reserved2', c.c_ssize_t), ('delay', c.c_int32), ('qualities1', c.c_int32),
    ('qualities2', c.c_int32), ('ratio', c.c_float), ('object', c.c_void_p),
    ('user', c.c_void_p), ('id', c.c_int32), ('version', c.c_int32),
    ('replace', Process), ('replace_double', c.c_void_p), ('future', c.c_char * 56),
]

class MidiEvent(c.Structure):
    _fields_ = [('type', c.c_int32), ('size', c.c_int32), ('offset', c.c_int32),
                ('flags', c.c_int32), ('length', c.c_int32), ('start', c.c_int32),
                ('midi', c.c_ubyte * 4), ('reserved', c.c_ubyte * 4)]

class Events(c.Structure):
    _fields_ = [('count', c.c_int32), ('reserved', c.c_ssize_t),
                ('events', c.POINTER(MidiEvent) * 1024)]

GetParameter = c.CFUNCTYPE(c.c_float, EffectPtr, c.c_int32)
SetParameter = c.CFUNCTYPE(None, EffectPtr, c.c_int32, c.c_float)


class WindowsSession:
    def __init__(self, request):
        path = Path(request["plugin"]).resolve(strict=True)
        if path.suffix.lower() != ".dll":
            raise ValueError("Expected a Windows VST2 DLL")
        with path.open("rb") as file:
            if file.read(2) != b"MZ":
                raise ValueError("Expected a Windows PE DLL")
            file.seek(60)
            file.seek(struct.unpack("<I", file.read(4))[0])
            signature, machine = struct.unpack("<4sH", file.read(6))
            file.seek(0)
            self.identity = hashlib.file_digest(file, "sha256").hexdigest()
        expected = 0x8664 if c.sizeof(c.c_void_p) == 8 else 0x14c
        if signature != b"PE\0\0" or machine != expected:
            raise ValueError("VST2 DLL and Windows worker bitness must match")
        self.architecture = "x86_64" if expected == 0x8664 else "i386"
        self.sample_rate = float(request["sample_rate"])
        self.block_size = request["block_size"]
        if not 8000 <= self.sample_rate <= 384000 or type(self.block_size) is not int or not 1 <= self.block_size <= 8192:
            raise ValueError("Invalid VST2 audio configuration")

        self.editor = None
        self.title = path.stem + " · Mirror VST2"

        @Dispatch
        def host(_effect, opcode, _index, _value, _pointer, _opt):
            if opcode == 15 and self.editor is not None:
                if 1 <= _index <= 8192 and 1 <= _value <= 8192:
                    self.editor.requested_size = (_index, _value)
                    return 1
                return 0
            return {1: 2400, 16: int(self.sample_rate), 17: self.block_size}.get(opcode, 0)

        self.host = host
        self.dll_directory = os.add_dll_directory(str(path.parent))
        self.effect = None
        try:
            self.dll = c.CDLL(str(path))
            entry = getattr(self.dll, "VSTPluginMain", None) or self.dll.main
            entry.argtypes = [Dispatch]
            entry.restype = EffectPtr
            effect = entry(self.host)
            if not effect or effect.contents.magic != 0x56737450 or not effect.contents.dispatch:
                raise ValueError("DLL did not return a valid VST2 effect")
            self.effect = effect
            self.plugin = effect.contents
            self.opened = False
            self.active = False
            self.inputs, self.outputs, self.params = self.plugin.inputs, self.plugin.outputs, self.plugin.parameters
            if (self.inputs not in (0, 1, 2) or self.outputs not in (1, 2)
                    or not 0 <= self.params <= 4096 or not self.plugin.replace):
                raise ValueError("Unsupported VST2 channels, parameters, or processing entry point")
            self.dispatch(0)
            self.opened = True
            self.dispatch(10, opt=self.sample_rate)
            self.dispatch(11, value=self.block_size)
            self.dispatch(12, value=1)
            self.active = True
            self.dispatch(71)
        except Exception:
            self.close(suppress=True)
            raise
        self.runtime = self

    def dispatch(self, opcode, index=0, value=0, pointer=None, opt=0.0):
        return self.plugin.dispatch(self.effect, opcode, index, value, pointer, opt)

    def diagnostics(self):
        return {"architecture": self.architecture}

    def describe(self):
        return {
            **self.diagnostics(), "binary_sha256": self.identity,
            "unique_id": self.plugin.id, "plugin_version": self.plugin.version,
            "inputs": self.inputs, "outputs": self.outputs,
            "is_instrument": bool(self.plugin.flags & 256),
            "sample_rate": self.sample_rate, "block_size": self.block_size,
            "latency_frames": max(0, self.plugin.delay), "parameters": self.parameter_info(),
            "programs": self.plugin.programs, "state_kind": self.state_kind,
            "native_editor_supported": bool(self.plugin.flags & 1),
        }

    @property
    def state_kind(self):
        return "chunk" if self.plugin.flags & 32 else "parameters"

    def get_parameter(self, index):
        if type(index) is not int or not 0 <= index < self.params or not self.plugin.get_parameter:
            raise ValueError("Invalid parameter index")
        value = GetParameter(self.plugin.get_parameter)(self.effect, index)
        return min(1., max(0., value)) if math.isfinite(value) else 0.

    def set_parameter(self, index, value):
        if (type(index) is not int or not 0 <= index < self.params or not self.plugin.set_parameter
                or type(value) not in (int, float) or not math.isfinite(value) or not 0 <= value <= 1):
            raise ValueError("Invalid parameter update")
        SetParameter(self.plugin.set_parameter)(self.effect, index, value)

    def parameter_info(self, indices=None):
        result = []
        for index in range(self.params) if indices is None else indices:
            item = {"id": index, "value": self.get_parameter(index)}
            for opcode, field in ((8, "name"), (6, "units"), (7, "display")):
                buffer = c.create_string_buffer(256)
                self.dispatch(opcode, index=index, pointer=buffer)
                item[field] = buffer.value.decode("utf-8", errors="replace")
            result.append(item)
        return result

    def process(self, request, audio):
        frames = request["frames"]
        if type(frames) is not int or not 1 <= frames <= self.block_size or len(audio) != frames * self.inputs * 4:
            raise ValueError("Invalid frame count or input payload")
        values = struct.unpack(f"<{frames * self.inputs}f", audio)
        if not all(math.isfinite(value) for value in values):
            raise ValueError("Non-finite input audio")
        for index, value in request.get("parameters", []):
            self.set_parameter(index, value)
        midi = request.get("midi", [])
        if len(midi) > MAX_EVENTS:
            raise ValueError("Too many MIDI events")
        if midi:
            events = Events()
            events.count = len(midi)
            messages = []
            for i, (offset, status, first, second) in enumerate(midi):
                if (any(type(v) is not int for v in (offset, status, first, second))
                        or not 0 <= offset < frames or not 128 <= status <= 255
                        or not 0 <= first <= 127 or not 0 <= second <= 127):
                    raise ValueError("Invalid MIDI event")
                messages.append(MidiEvent(1, c.sizeof(MidiEvent), offset, 0, 0, 0,
                                          (c.c_ubyte * 4)(status, first, second, 0)))
                events.events[i] = c.pointer(messages[-1])
            self.dispatch(25, pointer=c.byref(events))
        buffer = c.c_float * frames
        inputs = [buffer(*values[i * frames:(i + 1) * frames]) for i in range(self.inputs)]
        outputs = [buffer() for _ in range(self.outputs)]
        input_ptrs = (c.POINTER(c.c_float) * self.inputs)(*inputs)
        output_ptrs = (c.POINTER(c.c_float) * self.outputs)(*outputs)
        self.plugin.replace(self.effect, input_ptrs, output_ptrs, frames)
        values = [value for channel in outputs for value in channel]
        if not all(math.isfinite(value) for value in values):
            raise ValueError("Non-finite plugin audio")
        return struct.pack(f"<{len(values)}f", *values)

    def save_state(self):
        state = {"version": 1, "binary_sha256": self.identity, "kind": self.state_kind}
        if self.state_kind == "chunk":
            for scope in (0, 1):
                pointer = c.c_void_p()
                size = self.dispatch(23, index=scope, pointer=c.byref(pointer))
                if pointer and 0 < size <= MAX_STATE:
                    state["scope"] = scope
                    state["data"] = base64.b64encode(c.string_at(pointer, size)).decode("ascii")
                    return state
        # Some instruments advertise chunks before a preset has provided one.
        state["kind"] = "parameters"
        state["program"] = self.dispatch(3) if self.plugin.programs else None
        state["values"] = [self.get_parameter(i) for i in range(self.params)]
        return state

    def load_state(self, state):
        if (state.get("version"), state.get("binary_sha256")) != (1, self.identity):
            raise ValueError("State is incompatible with this VST2 DLL")
        kind = state.get("kind")
        if kind == "chunk" and self.state_kind == "chunk":
            encoded = state["data"]
            if len(encoded) > (MAX_STATE + 2) // 3 * 4:
                raise ValueError("Oversized VST2 state chunk")
            data = base64.b64decode(encoded, validate=True)
            if not 0 < len(data) <= MAX_STATE:
                raise ValueError("Invalid VST2 state chunk")
            scope = state.get("scope", 0)
            if type(scope) is not int or scope not in (0, 1):
                raise ValueError("Invalid VST2 chunk scope")
            self.dispatch(24, index=scope, value=len(data), pointer=c.create_string_buffer(data))
        elif kind == "parameters":
            values = state["values"]
            program = state["program"]
            if len(values) != self.params:
                raise ValueError("Invalid VST2 parameter state")
            if self.plugin.programs:
                if type(program) is not int or not 0 <= program < self.plugin.programs:
                    raise ValueError("Invalid VST2 program")
                self.dispatch(2, value=program)
            for i, value in enumerate(values):
                self.set_parameter(i, value)
        else:
            raise ValueError("State representation is incompatible with this VST2 DLL")
        return self.parameter_info()

    def editor_command(self, operation):
        if operation == "hide_editor":
            if self.editor is not None:
                self.editor.close()
            return {"editor_open": False}
        if not self.plugin.flags & 1:
            return {"editor_open": False, "editor_error": "This VST2 plug-in has no native editor"}
        try:
            if self.editor is None:
                from windows_editor import Editor
                self.editor = Editor(self.dispatch, self.title)
            if self.editor.window:
                self.editor.close()
            else:
                self.editor.open()
            return {"editor_open": bool(self.editor.window)}
        except OSError as error:
            return {"editor_open": False, "editor_error": str(error)}

    def pump_editor(self):
        if self.editor is not None and self.editor.window:
            self.editor.pump()

    def editor_open(self):
        return self.editor is not None and bool(self.editor.window)

    def close(self, suppress=False):
        try:
            if self.editor is not None:
                self.editor.close()
            if self.effect:
                if self.active:
                    self.dispatch(72)
                    self.dispatch(12, value=0)
                if self.opened:
                    self.dispatch(1)
        except Exception:
            if not suppress:
                raise
        finally:
            self.effect = None
            self.dll_directory.close()
