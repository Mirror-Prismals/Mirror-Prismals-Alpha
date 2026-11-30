#!/usr/bin/env python3
"""Exercise both Intel Mac VST2 ABIs through the Rust worker on Apple Silicon."""

import argparse
import hashlib
import math
import os
from pathlib import Path
import platform
import plistlib
import queue
import struct
import subprocess
import sys
import tempfile
import threading

sys.dont_write_bytecode = True
COMPAT = Path(__file__).resolve().parents[2] / "Platform" / "Vst2Compat"
sys.path.insert(0, str(COMPAT))
from protocol import VERSION, receive, send

# This text-only linker stub gives classic ld the legacy libSystem identity.
# The gain fixture has no imports. Other variants exercise bounded guest API
# behavior. The worker never loads this stub.
LIBSYSTEM = """\
--- !tapi-tbd
tbd-version: 4
targets: [ i386-macos, x86_64-macos ]
install-name: '/usr/lib/libSystem.B.dylib'
exports:
  - targets: [ i386-macos, x86_64-macos ]
    symbols: [ dyld_stub_binder, _memcpy, _powf, _pow, _dlopen, _dlsym, _dlclose,
               _fopen, _fread, _fclose, ___error, _snprintf, _MirrorFixtureUnavailable ]
...
"""

LIBRARY_FIXTURE = """\
static volatile float library_gain;

__attribute__((constructor)) static void prepare_library(void) {
    library_gain = 0.5f;
}

__attribute__((visibility("default"))) float MirrorFixtureLibraryGain(void) {
    return library_gain;
}
"""

# Small freestanding gain fixture. Apple clang supplies the actual SysV AMD64
# and Darwin i386 cdecl ABI, including the x87 float return on i386.
FIXTURE = r"""
typedef __INTPTR_TYPE__ Word;
typedef struct Effect Effect;
typedef Word (*Dispatcher)(Effect *, int, int, Word, void *, float);
typedef void (*Process)(Effect *, float **, float **, int);
struct Effect {
    int magic;
    Dispatcher dispatch;
    Process process;
    void (*set)(Effect *, int, float);
    float (*get)(Effect *, int);
    int programs, parameters, inputs, outputs, flags;
    Word reserved1, reserved2;
    int delay, real_qualities, offline_qualities;
    float ratio;
    void *object, *user;
    int id, version;
    Process process_replacing;
    void *process_double_replacing;
    char future[56];
};
typedef struct {
    double sample_position, sample_rate, nanoseconds, ppq_position, tempo;
    double bar_start, cycle_start, cycle_end;
    int numerator, denominator, smpte_offset, smpte_rate, samples_to_next_clock, flags;
} TimeInfo;

_Static_assert(__builtin_offsetof(Effect, process_replacing) == (sizeof(Word) == 8 ? 120 : 80),
               "unexpected VST2 processReplacing offset");
_Static_assert(sizeof(TimeInfo) == 88 && __builtin_offsetof(TimeInfo, flags) == 84,
               "unexpected VST2 time-info layout");

#ifdef MISSING_IMPORT
extern void MirrorFixtureUnavailable(void);
static void (*volatile missing_callback)(void) = MirrorFixtureUnavailable;
#endif
#ifdef STDIO_BOUNDARY
typedef void FileToken;
typedef __SIZE_TYPE__ Size;
extern FileToken *fopen(const char *, const char *);
extern Size fread(void *, Size, Size, FileToken *);
extern int fclose(FileToken *);
extern int *__error(void);
extern int snprintf(char *, Size, const char *, ...);
static FileToken *(*volatile guest_fopen)(const char *, const char *) = fopen;
static Size (*volatile guest_fread)(void *, Size, Size, FileToken *) = fread;
static int (*volatile guest_fclose)(FileToken *) = fclose;
static int *(*volatile guest_errno)(void) = __error;
static int (*volatile guest_snprintf)(char *, Size, const char *, ...) = snprintf;

static int stdio_fixture_version(void) {
    enum { darwin_enoent = 2, darwin_erofs = 30 };
    const unsigned char expected[] = {0x21, 0x00, 0x99, 0x5a, 0x0a};
    const char *allowed = "fixture-stdio.bin";
    unsigned char bytes[sizeof(expected) + 1] = {0};
    FileToken *file = guest_fopen(allowed, "rb");
    if (!file) return 101;
    const Size count = guest_fread(bytes, 1, sizeof(expected), file);
    const Size past_end = guest_fread(bytes + sizeof(expected), 1, 1, file);
    if (guest_fclose(file) != 0 || count != sizeof(expected) || past_end != 0) return 102;
    for (Size index = 0; index < sizeof(expected); ++index)
        if (bytes[index] != expected[index]) return 103;

    int *error = guest_errno();
    if (!error) return 104;
    *error = 0;
    if (guest_fopen("../../../fixture-stdio-outside.bin", "rb") || *error != darwin_enoent) return 105;
    *error = 0;
    if (guest_fopen("fixture-stdio-link.bin", "rb") || *error != darwin_enoent) return 106;
    *error = 0;
    if (guest_fopen(allowed, "wb") || *error != darwin_erofs) return 107;
    *error = 0;
    if (guest_fopen(allowed, "rb+") || *error != darwin_erofs) return 108;

    char short_text[6] = {'?', '?', '?', '?', '?', '!'};
    const int length = guest_snprintf(short_text, 5, "%d:%s", -5, "mirror");
    if (length != 9 || short_text[0] != '-' || short_text[1] != '5'
        || short_text[2] != ':' || short_text[3] != 'm'
        || short_text[4] != '\0' || short_text[5] != '!') return 109;
    return 1;
}
#endif
#ifdef LINKED_LIBRARY
extern float MirrorFixtureLibraryGain(void);
static float (*volatile guest_library_gain)(void) = MirrorFixtureLibraryGain;
static float plugin_initial_gain;

__attribute__((constructor)) static void prepare_plugin(void) {
    plugin_initial_gain = guest_library_gain();
}
#endif
#if defined(LIBC_IMPORT) || defined(EXIT_HANDLERS)
extern void *dlopen(const char *, int);
extern void *dlsym(void *, const char *);
extern int dlclose(void *);
static void *(*volatile guest_dlopen)(const char *, int) = dlopen;
static void *(*volatile guest_dlsym)(void *, const char *) = dlsym;
static int (*volatile guest_dlclose)(void *) = dlclose;

static void *open_guest_libsystem(void) {
    enum { RTLD_NOW = 2 };
    return guest_dlopen("/usr/lib/libSystem.B.dylib", RTLD_NOW);
}
#endif
#ifdef LIBC_IMPORT
typedef void *(*CopyBytes)(void *, const void *, __SIZE_TYPE__);
extern void *memcpy(void *, const void *, __SIZE_TYPE__);
extern float powf(float, float);
extern double pow(double, double);
static CopyBytes volatile guest_memcpy = memcpy;
static float (*volatile guest_powf)(float, float) = powf;
static double (*volatile guest_pow)(double, double) = pow;

static int valid_dynamic_copy(void) {
    void *library = open_guest_libsystem();
    if (!library) return 0;
    CopyBytes copy = (CopyBytes)guest_dlsym(library, "memcpy");
    const unsigned char source[4] = {0x17, 0x00, 0x9d, 0xff};
    unsigned char target[4] = {0};
    const int copied = copy && copy(target, source, sizeof(source)) == target
        && target[0] == source[0] && target[1] == source[1]
        && target[2] == source[2] && target[3] == source[3];
    return guest_dlclose(library) == 0 && copied;
}
#endif

static Effect effect;
static Dispatcher host;
static int opened, active, started, block_size;
static float rate, gain;
static double expected_position;

#ifdef EXIT_HANDLERS
typedef int (*RegisterDestructor)(void (*)(void *), void *, void *);
typedef void (*FinalizeDestructors)(void *);
typedef int (*RegisterAtExit)(void (*)(void));
static RegisterDestructor register_destructor;
static int dso_a, dso_b, fail_on_close;
static int tags[] = {1, 2, 3, 4};
static unsigned exit_trace;
#ifdef __i386__
enum { first_finalize = 0x31, final_trace = 0x314 };
#else
enum { first_finalize = 0x341, final_trace = 0x341 };
#endif

static void record_destructor(void *argument) {
    const int tag = *(const int *)argument;
    if (tag == 2 && (exit_trace != ((final_trace << 4) | 5) || fail_on_close)) __builtin_trap();
    exit_trace = (exit_trace << 4) | tag;
    if (tag == 3 && register_destructor(record_destructor, &tags[3], &dso_a) != 0) __builtin_trap();
}

static void record_atexit(void) {
    if (opened || active || started || exit_trace != final_trace) __builtin_trap();
    exit_trace = (exit_trace << 4) | 5;
}

static int valid_exit_callbacks(void) {
    void *library = open_guest_libsystem();
    if (!library) return 0;
    register_destructor = (RegisterDestructor)guest_dlsym(library, "__cxa_atexit");
    FinalizeDestructors finalize = (FinalizeDestructors)guest_dlsym(library, "__cxa_finalize");
    RegisterAtExit register_atexit = (RegisterAtExit)guest_dlsym(library, "atexit");
    if (!register_destructor || !finalize || !register_atexit) return 0;
    if (register_destructor(record_destructor, &tags[0], &dso_a) != 0
        || register_destructor(record_destructor, &tags[1], &dso_b) != 0
        || register_destructor(record_destructor, &tags[2], &dso_a) != 0
        || register_atexit(record_atexit) != 0) return 0;
    finalize(&dso_a);
    if (exit_trace != first_finalize) return 0;
    finalize(&dso_a);
    if (exit_trace != final_trace) return 0;
    finalize(&dso_a);
    return exit_trace == final_trace && guest_dlclose(library) == 0;
}
#endif

static int valid_time_info(Effect *self, int rendering) {
    enum { playing = 2, nanos_valid = 0x100, ppq_valid = 0x200,
           tempo_valid = 0x400, bars_valid = 0x800, meter_valid = 0x2000 };
    const int validity = ppq_valid | tempo_valid | meter_valid;
#ifdef __i386__
    const int transport = rendering ? playing : 0;
#else
    const int transport = 0;
#endif
    const TimeInfo *time = (const TimeInfo *)host(
        self, 7, 0, validity | nanos_valid | bars_valid | playing, 0, 0);
    const double expected_ppq = expected_position / 48000.0 * 2.0;
    if (!time || time->sample_position != expected_position || time->sample_rate != 48000.0
        || time->tempo != 120.0 || time->numerator != 4 || time->denominator != 4
        || !(time->ppq_position >= expected_ppq - 1e-12 && time->ppq_position <= expected_ppq + 1e-12)
        || time->flags != (validity | transport)) return 0;
    time = (const TimeInfo *)host(self, 7, 0, tempo_valid | nanos_valid, 0, 0);
    return time && time->flags == (tempo_valid | transport);
}

static Word dispatch(Effect *self, int op, int index, Word value, void *pointer, float option) {
    char *text = pointer;
    switch (op) {
    case 0: opened = 1; return 0;
    case 1: opened = 0; return 0;
    case 3: return 0;
    case 6: if (text && index == 0) text[0] = 0; return 1;
    case 7: if (text && index == 0) { text[0] = 'x'; text[1] = 0; } return 1;
    case 8:
        if (text && index == 0 && valid_time_info(self, 0)) {
            text[0] = 'G'; text[1] = 'a'; text[2] = 'i'; text[3] = 'n'; text[4] = 0;
        }
        return 1;
    case 10: rate = option; return 0;
    case 11: block_size = (int)value; return 0;
    case 12: active = value != 0; return 0;
    case 58: return 2400;
    case 71: started = 1; return 1;
    case 72: started = 0; return 1;
    default: return 0;
    }
}

static void set(Effect *self, int index, float value) {
#ifdef MISSING_IMPORT
    if (value == 0.75f) missing_callback();
#endif
#ifdef EXIT_HANDLERS
    fail_on_close = value == 0.75f;
#endif
    if (index == 0) gain = value;
}
static float get(Effect *self, int index) { return index == 0 ? gain : 0; }

static void process(Effect *self, float **input, float **output, int frames) {
    int ready = opened && active && started && frames <= block_size
        && host(self, 16, 0, 0, 0, 0) == (Word)rate
        && host(self, 17, 0, 0, 0, 0) == block_size
        && valid_time_info(self, 1);
#ifdef LIBC_IMPORT
    ready = ready && guest_powf(2.0f, 3.0f) == 8.0f && guest_pow(4.0, 3.0) == 64.0;
#endif
    for (int channel = 0; channel < 2; ++channel) {
#ifdef LIBC_IMPORT
        float sample = 0;
        if (guest_memcpy(&sample, input[channel], sizeof(sample)) != &sample || sample != input[channel][0])
            ready = 0;
#endif
        for (int frame = 0; frame < frames; ++frame)
            output[channel][frame] = ready ? input[channel][frame] * gain : -2.0f;
    }
    expected_position += frames;
}

__attribute__((visibility("default"))) Effect *VSTPluginMain(Dispatcher callback) {
    if (!callback || callback(0, 1, 0, 0, 0, 0) != 2400) return 0;
#ifdef LIBC_IMPORT
    if (!valid_dynamic_copy()) return 0;
#endif
#ifdef EXIT_HANDLERS
    if (!valid_exit_callbacks()) return 0;
#endif
    host = callback;
#ifdef LINKED_LIBRARY
    if (plugin_initial_gain != 0.5f) return 0;
    gain = plugin_initial_gain;
#else
    gain = 0.5f;
#endif
    expected_position = 0.0;
    effect.magic = 0x56737450;
    effect.dispatch = dispatch;
    effect.set = set;
    effect.get = get;
    effect.programs = effect.parameters = 1;
    effect.inputs = effect.outputs = 2;
    effect.flags = 1 << 4;
    effect.id = 0x4d475354;
#ifdef STDIO_BOUNDARY
    effect.version = stdio_fixture_version();
#else
    effect.version = 1;
#endif
    effect.process_replacing = process;
    return &effect;
}
"""


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def compile_fixture(directory, arch, *, variant="gain", library=None):
    source = directory / "fixture.c"
    name = f"{variant}-{arch}"
    bundle = directory / f"{name}.vst"
    binary = bundle / "Contents" / "MacOS" / name
    binary.parent.mkdir(parents=True)
    command = [
        "xcrun", "clang", "-target", f"{arch}-apple-macos10.5",
        "-std=c11", "-O2", "-fvisibility=hidden", "-bundle", "-nostdlib",
        "-fno-stack-protector", "-fno-builtin", "-Wl,-ld_classic,-no_fixup_chains",
        "-L", str(directory), "-lSystem", str(source), "-o", str(binary),
    ]
    definitions = {
        "libc-import": "-DLIBC_IMPORT", "exit-handlers": "-DEXIT_HANDLERS",
        "missing-import": "-DMISSING_IMPORT", "linked-library": "-DLINKED_LIBRARY",
        "stdio-boundary": "-DSTDIO_BOUNDARY",
    }
    if variant in definitions:
        command.insert(5, definitions[variant])
    if library is not None:
        command.insert(-2, str(library))
    result = subprocess.run(command, capture_output=True, text=True, timeout=20)
    require(result.returncode == 0, f"Could not build {name}:\n{result.stderr}")
    # Point the bundle lookup at the Mach-O executable with a real plist.
    (bundle / "Contents" / "Info.plist").write_bytes(plistlib.dumps({
        "CFBundleExecutable": name, "CFBundlePackageType": "BNDL",
        "CFBundleIdentifier": f"local.mirror.vst2-fixture.{name}",
    }))
    return bundle, hashlib.sha256(binary.read_bytes()).hexdigest()


def compile_library(directory):
    source = directory / "fixture_library.c"
    source.write_text(LIBRARY_FIXTURE, encoding="utf-8")
    library = directory / "libMirrorFixture.dylib"
    command = [
        "xcrun", "clang", "-target", "x86_64-apple-macos10.5",
        "-std=c11", "-O2", "-fvisibility=hidden", "-dynamiclib", "-nostdlib",
        "-fno-stack-protector", "-fno-builtin", "-Wl,-ld_classic,-no_fixup_chains",
        "-Wl,-image_base,0x100000000,-install_name,@rpath/libMirrorFixture.dylib",
        "-L", str(directory), "-lSystem", str(source), "-o", str(library),
    ]
    result = subprocess.run(command, capture_output=True, text=True, timeout=20)
    require(result.returncode == 0, f"Could not build guest library:\n{result.stderr}")
    return library


class Worker:
    def __init__(self, executable, environment, stderr):
        self.process = subprocess.Popen(
            [str(executable)], env=environment, stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, stderr=stderr, bufsize=0,
        )
        self.replies = queue.Queue()
        self.next_id = 1
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()

    def read(self):
        try:
            while True:
                self.replies.put(receive(self.process.stdout))
        except Exception as error:
            self.replies.put(error)

    def request(self, op, *, audio=b"", error=False, **fields):
        request_id = self.next_id
        self.next_id += 1
        send(self.process.stdin, dict(fields, op=op, version=VERSION, id=request_id), audio)
        return self.response(request_id, error)

    def response(self, request_id, error):
        try:
            reply = self.replies.get(timeout=8)
        except queue.Empty as exc:
            raise TimeoutError("No VST2 worker response within eight seconds") from exc
        if isinstance(reply, Exception):
            raise RuntimeError(f"Worker closed its response stream: {reply}")
        message, audio = reply
        require(message.get("version") == VERSION and message.get("id") == request_id,
                f"Worker response identity mismatch: {message}")
        if error:
            require(message.get("ok") is False and message.get("error") and not audio,
                    f"Worker accepted malformed input: {message}")
            return message["error"]
        require(message.get("ok") is True, f"Worker rejected valid input: {message}")
        return message["result"], audio

    def expect_exit(self, *, failed=False):
        code = self.process.wait(timeout=5)
        require((code != 0) == failed, f"Unexpected worker exit status {code}")

    def __enter__(self):
        return self

    def __exit__(self, *_):
        try:
            if self.process.poll() is None:
                self.process.kill()
                self.process.wait(timeout=5)
        finally:
            self.reader.join(timeout=1)
            self.process.stdin.close()
            if not self.reader.is_alive():
                self.process.stdout.close()


def open_effect(worker, bundle, digest, arch, *, experimental=False, libraries=()):
    meta, audio = worker.request("open", plugin=str(bundle), architecture=arch,
                                 sample_rate=48000, block_size=64, experimental=experimental,
                                 libraries=[str(path) for path in libraries])
    require(not audio, "Open returned audio")
    require(meta["architecture"] == arch and meta["rosetta_used"] is False,
            "Worker did not report the requested emulated Intel ABI")
    require(meta["binary_sha256"] == digest and meta["unique_id"] == 0x4D475354,
            "Worker reported the wrong guest binary identity")
    require((meta["inputs"], meta["outputs"], meta["sample_rate"], meta["block_size"]) == (2, 2, 48000, 64),
            "Worker reported an incorrect audio layout")
    require(len(meta["parameters"]) == 1 and meta["parameters"][0]["name"] == "Gain",
            "Guest parameter metadata or stopped transport did not match the fixture")
    require(meta["parameters"][0]["value"] == 0.5, "Initial guest gain is incorrect")
    return meta


def check_gain(worker, gain, *, frames=64):
    stereo = [
        (index % 16 - 8) / 16 for index in range(frames)
    ] + [
        (index % 8 - 4) / 8 for index in range(frames)
    ]
    pcm_format = f"<{2 * frames}f"
    result, audio = worker.request("process", frames=frames, audio=struct.pack(pcm_format, *stereo))
    require(result["frames"] == frames and result["channels"] == 2 and len(audio) == 8 * frames,
            "Worker returned the wrong planar PCM layout")
    seconds = result["process_seconds"]
    require(math.isfinite(seconds) and seconds >= 0, "Invalid worker process time")
    output = struct.unpack(pcm_format, audio)
    require(all(actual == expected * gain for actual, expected in zip(output, stereo)),
            "Guest gain output, host lifecycle, or transport did not match the fixture")
    return max(map(abs, output))


def check_architecture(executable, environment, directory, arch):
    bundle, digest = compile_fixture(directory, arch)
    with tempfile.TemporaryFile() as stderr:
        try:
            with Worker(executable, environment, stderr) as worker:
                open_effect(worker, bundle, digest, arch)
                initial = check_gain(worker, 0.5)
                saved, _ = worker.request("save_state")
                require(saved["state"]["values"] == [0.5], "Saved gain value does not match")
                changed, _ = worker.request("set_parameter", index=0, value=0.25)
                require(changed["value"] == 0.25, "Guest gain change was not accepted")
                check_gain(worker, 0.25, frames=32)
                restored, _ = worker.request("load_state", state=saved["state"])
                require(restored["parameters"][0]["value"] == 0.5, "Guest gain was not restored")
                require(restored["parameters"][0]["name"] == "Gain",
                        "Stopped transport did not retain the rendered sample position")
                check_gain(worker, 0.5)
                worker.request("close")
                worker.expect_exit()
            with Worker(executable, environment, stderr) as worker:
                open_effect(worker, bundle, digest, arch)
                check_gain(worker, 0.5)
                # A valid framed process request with deliberately truncated PCM
                # must fail and terminate after the earlier successful block.
                error = worker.request("process", frames=64, audio=b"bad", error=True)
                require("audio input" in error, f"Expected malformed PCM error: {error}")
                worker.expect_exit(failed=True)
                print(f"{arch}: gain/state/transport/close passed, peak={initial:.3f}; bad PCM rejected", flush=True)
        except Exception:
            stderr.seek(0)
            print(stderr.read().decode(errors="replace"), file=sys.stderr, end="")
            raise


def check_libc_import(executable, environment, directory, arch):
    bundle, digest = compile_fixture(directory, arch, variant="libc-import")
    with tempfile.TemporaryFile() as stderr, Worker(executable, environment, stderr) as worker:
        open_effect(worker, bundle, digest, arch)
        check_gain(worker, 0.5)
        worker.request("close")
        worker.expect_exit()
        print(f"{arch}: guest dlopen/dlsym/dlclose, memcpy, powf and pow passed", flush=True)


def check_stdio_boundary(executable, environment, directory, arch):
    bundle, digest = compile_fixture(directory, arch, variant="stdio-boundary")
    resources = bundle / "Contents" / "Resources"
    resources.mkdir()
    expected = bytes((0x21, 0x00, 0x99, 0x5A, 0x0A))
    allowed = resources / "fixture-stdio.bin"
    allowed.write_bytes(expected)
    outside = directory / "fixture-stdio-outside.bin"
    outside.write_bytes(b"this file is outside the plug-in")
    (resources / "fixture-stdio-link.bin").symlink_to(outside)
    diagnostics = {
        101: "could not open the bundle resource",
        102: "incorrect read count, EOF or close result",
        103: "bundle resource bytes did not match",
        104: "guest errno pointer was missing",
        105: "path traversal did not return ENOENT",
        106: "external symlink did not return ENOENT",
        107: "write open did not return EROFS",
        108: "update open did not return EROFS",
        109: "snprintf truncation or return length did not match",
    }
    with tempfile.TemporaryFile() as stderr, Worker(executable, environment, stderr) as worker:
        meta = open_effect(worker, bundle, digest, arch)
        stage = meta["plugin_version"]
        require(stage == 1, f"Guest stdio fixture failed: {diagnostics.get(stage, stage)}")
        check_gain(worker, 0.5)
        worker.request("close")
        worker.expect_exit()
    require(allowed.read_bytes() == expected, "Guest write attempt changed the bundle resource")
    print(f"{arch}: bundle stdio read, resource boundary, EROFS and snprintf passed", flush=True)


def check_exit_handlers(executable, environment, directory, arch):
    bundle, digest = compile_fixture(directory, arch, variant="exit-handlers")
    with tempfile.TemporaryFile() as stderr:
        with Worker(executable, environment, stderr) as worker:
            open_effect(worker, bundle, digest, arch)
            check_gain(worker, 0.5)
            worker.request("close")
            worker.expect_exit()
        with Worker(executable, environment, stderr) as worker:
            open_effect(worker, bundle, digest, arch)
            # A repeated callback traps in the ordinary run. Arm the final
            # callback here to prove that close reached the callback list at all.
            worker.request("set_parameter", index=0, value=0.75)
            error = worker.request("close", error=True)
            require("guest exit handlers" in error, f"Expected guest exit-handler fault: {error}")
            worker.expect_exit(failed=True)
    print(f"{arch}: dynamically resolved C/C++ exit, DSO order and close passed", flush=True)


def check_guest_library(executable, environment, directory):
    arch = "x86_64"
    library = compile_library(directory)
    bundle, digest = compile_fixture(directory, arch, variant="linked-library", library=library)
    bundle_binary = bundle / "Contents" / "MacOS" / f"linked-library-{arch}"
    with tempfile.TemporaryFile() as stderr:
        for libraries, expected in (([], "_MirrorFixtureLibraryGain"),
                                    ([str(bundle_binary)], "support library must be MH_DYLIB")):
            with Worker(executable, environment, stderr) as worker:
                error = worker.request("open", plugin=str(bundle), architecture=arch,
                                       sample_rate=48000, block_size=64, libraries=libraries, error=True)
                require(expected in error, f"Expected guest library error {expected!r}: {error}")
                worker.expect_exit(failed=True)
        with Worker(executable, environment, stderr) as worker:
            open_effect(worker, bundle, digest, arch, libraries=(library,))
            check_gain(worker, 0.5)
            saved, _ = worker.request("save_state")
            require(saved["state"]["values"] == [0.5], "Guest library gain was not saved")
            worker.request("set_parameter", index=0, value=0.25)
            check_gain(worker, 0.25)
            worker.request("load_state", state=saved["state"])
            check_gain(worker, 0.5)
            worker.request("close")
            worker.expect_exit()
    print(f"{arch}: guest library initialized first, rendered and restored state; invalid libraries rejected", flush=True)


def check_missing_import(executable, environment, directory, arch):
    bundle, digest = compile_fixture(directory, arch, variant="missing-import")
    missing = "_MirrorFixtureUnavailable"
    if arch == "x86_64":
        with tempfile.TemporaryFile() as stderr, Worker(executable, environment, stderr) as worker:
            error = worker.request("open", plugin=str(bundle), architecture=arch,
                                   sample_rate=48000, block_size=64, error=True)
            require(missing in error, f"Expected strict missing guest import error: {error}")
            worker.expect_exit(failed=True)
    with tempfile.TemporaryFile() as stderr, Worker(executable, environment, stderr) as worker:
        meta = open_effect(worker, bundle, digest, arch, experimental=arch == "x86_64")
        require(meta["unresolved_imports"] == [missing], "Worker omitted the unused unresolved import")
        check_gain(worker, 0.5)
        error = worker.request("set_parameter", index=0, value=0.75, error=True)
        require(missing in error, f"Expected named guest import fault: {error}")
        worker.expect_exit(failed=True)
        print(f"{arch}: unused unresolved guest import reported; access rejected", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--worker", type=Path, required=True, help="Native arm64 Rust worker executable")
    parser.add_argument("--unicorn", type=Path, help="ARM64 Unicorn dylib. Defaults to MIRROR_VST2_UNICORN.")
    parser.add_argument("--arch", choices=("x86_64", "i386"), action="append",
                        help="Run one or both guest architectures. Defaults to both.")
    args = parser.parse_args()
    if sys.platform != "darwin" or platform.machine() != "arm64":
        parser.error("Run on native arm64 macOS")
    executable = args.worker.resolve(strict=True)
    library_path = args.unicorn or os.environ.get("MIRROR_VST2_UNICORN")
    if not library_path:
        parser.error("Set --unicorn or MIRROR_VST2_UNICORN")
    environment = dict(os.environ, MIRROR_VST2_UNICORN=str(Path(library_path).resolve(strict=True)))
    with tempfile.TemporaryDirectory(prefix="mirror-macos-vst2-rust-") as name:
        directory = Path(name)
        (directory / "libSystem.tbd").write_text(LIBSYSTEM, encoding="utf-8")
        (directory / "fixture.c").write_text(FIXTURE, encoding="utf-8")
        architectures = args.arch or ["x86_64", "i386"]
        for arch in dict.fromkeys(architectures):
            check_architecture(executable, environment, directory, arch)
            check_libc_import(executable, environment, directory, arch)
            check_stdio_boundary(executable, environment, directory, arch)
            check_exit_handlers(executable, environment, directory, arch)
            check_missing_import(executable, environment, directory, arch)
        if "x86_64" in architectures:
            check_guest_library(executable, environment, directory)


if __name__ == "__main__":
    main()
