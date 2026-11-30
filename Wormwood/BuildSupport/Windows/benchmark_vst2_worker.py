#!/usr/bin/env python3
"""Compare the Windows Python and Rust VST2 workers against the same instrument."""

import argparse
from collections import defaultdict
import ctypes
from ctypes import wintypes
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import queue
import struct
import subprocess
import sys
import threading
import time

WORKER_DIR = Path(__file__).resolve().parents[2] / "Platform" / "Vst2Compat"
sys.path.insert(0, str(WORKER_DIR))
from protocol import VERSION, receive, send

PYTHON_ENTRY = (
    "import pathlib,runpy,sys; p=sys.argv[1]; "
    "sys.path.insert(0,str(pathlib.Path(p).parent)); runpy.run_path(p,run_name='__main__')"
)
NOTES = (48, 55, 60, 64)
SIGNAL_THRESHOLD = 1e-6


class PipeWorker:
    """Use one blocking pipe thread for both backends with bounded host waits."""

    def __init__(self, command, log, deadline):
        self.deadline = deadline
        self.sequence = 0
        self.pending = queue.Queue(1)
        self.child = subprocess.Popen(
            command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log,
            bufsize=0, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        self.thread = threading.Thread(target=self.service, name="benchmark-vst2-pipe", daemon=True)
        try:
            self.thread.start()
        except BaseException:
            self.child.kill()
            self.child.wait(timeout=5)
            raise

    def service(self):
        while (job := self.pending.get()) is not None:
            request, pcm, reply = job
            try:
                send(self.child.stdin, request, pcm)
                packet = receive(self.child.stdout)
            except Exception as error:
                reply.put(error)
                break
            reply.put(packet)

    def remaining(self):
        seconds = self.deadline - time.perf_counter()
        if seconds <= 0:
            raise TimeoutError("Benchmark wall time limit reached")
        return seconds

    def request(self, op, *, timeout=2, pcm=b"", **fields):
        timeout = min(timeout, self.remaining())
        self.sequence += 1
        request = dict(fields, version=VERSION, id=self.sequence, op=op)
        reply = queue.Queue(1)
        start = time.perf_counter()
        self.pending.put_nowait((request, pcm, reply))
        try:
            packet = reply.get(timeout=timeout)
        except queue.Empty as error:
            raise TimeoutError(f"{op} timed out after {timeout:.3f}s") from error
        elapsed = time.perf_counter() - start
        if isinstance(packet, Exception):
            raise RuntimeError(f"{op} pipe failed: {packet}") from packet
        message, output = packet
        if message.get("version") != VERSION or message.get("id") != self.sequence:
            raise RuntimeError(f"{op} response identity mismatch")
        if message.get("ok") is not True:
            raise RuntimeError(f"{op}: {message.get('error', 'Worker rejected request')}")
        result = message.get("result")
        if not isinstance(result, dict):
            raise RuntimeError(f"{op} returned an invalid result")
        return result, output, elapsed

    def close(self):
        self.request("close", timeout=5)
        if self.child.wait(timeout=min(5, self.remaining())) != 0:
            raise RuntimeError(f"Worker exited with code {self.child.returncode}")

    def __enter__(self):
        return self

    def __exit__(self, *_exc):
        try:
            if self.child.poll() is None:
                self.child.kill()
                self.child.wait(timeout=5)
        finally:
            try:
                self.pending.get_nowait()
            except queue.Empty:
                pass
            self.pending.put_nowait(None)
            self.thread.join(timeout=2)
            if not self.thread.is_alive():
                self.child.stdin.close()
                self.child.stdout.close()


def desktop_session():
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    session_for = kernel.ProcessIdToSessionId
    session_for.argtypes = [wintypes.DWORD, ctypes.POINTER(wintypes.DWORD)]
    session_for.restype = wintypes.BOOL
    session = wintypes.DWORD()
    if not session_for(os.getpid(), ctypes.byref(session)):
        raise ctypes.WinError(ctypes.get_last_error())
    return session.value


def visible_editor_count(pid):
    user = ctypes.WinDLL("user32", use_last_error=True)
    callback_type = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    owner, visible, minimized, client_rect = (
        user.GetWindowThreadProcessId, user.IsWindowVisible, user.IsIconic, user.GetClientRect
    )
    owner.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
    owner.restype = wintypes.DWORD
    for function in (visible, minimized):
        function.argtypes = [wintypes.HWND]
        function.restype = wintypes.BOOL
    client_rect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
    client_rect.restype = wintypes.BOOL
    count = 0

    @callback_type
    def visit(window, _):
        nonlocal count
        process = wintypes.DWORD()
        rect = wintypes.RECT()
        if (owner(window, ctypes.byref(process)) and process.value == pid and visible(window)
                and not minimized(window) and client_rect(window, ctypes.byref(rect))
                and rect.right > 0 and rect.bottom > 0):
            count += 1
        return True

    enumerate_windows = user.EnumWindows
    enumerate_windows.argtypes = [callback_type, wintypes.LPARAM]
    enumerate_windows.restype = wintypes.BOOL
    if not enumerate_windows(visit, 0):
        raise ctypes.WinError(ctypes.get_last_error())
    return count


def statistics(values):
    values = sorted(values)

    def percentile(fraction):
        index = max(0, math.ceil(len(values) * fraction) - 1)
        return values[index] * 1000

    return {
        "p50_ms": percentile(0.50), "p95_ms": percentile(0.95),
        "p99_ms": percentile(0.99), "max_ms": values[-1] * 1000,
    }


def notes_for_block(first, frames, on, off):
    events = []
    for position, status, velocity in ((on, 0x90, 96), (off, 0x80, 0)):
        if first <= position < first + frames:
            events.extend([position - first, status, note, velocity] for note in NOTES)
    return events


def verify_metadata(meta, dll_digest, rate, frames):
    if meta.get("binary_sha256") != dll_digest:
        raise ValueError("Worker-reported DLL hash differs from the selected DLL")
    if meta.get("sample_rate") != rate or meta.get("block_size") != frames:
        raise ValueError("Worker-reported audio configuration differs from the request")
    if meta.get("is_instrument") is not True:
        raise ValueError("Use a MIDI-capable VST2 instrument")
    inputs, outputs = meta.get("inputs"), meta.get("outputs")
    if type(inputs) is not int or type(outputs) is not int or not 0 <= inputs <= 2 or outputs != 2:
        raise ValueError("Expected zero to two inputs and exactly two outputs")
    return inputs, outputs


def benchmark(worker, args, rate, frames, editor_open, dll_digest):
    meta, _, startup = worker.request(
        "open", timeout=30, plugin=str(args.plugin), sample_rate=rate, block_size=frames,
    )
    inputs, outputs = verify_metadata(meta, dll_digest, rate, frames)
    editor_seconds = None
    if editor_open:
        result, _, editor_seconds = worker.request("toggle_editor", timeout=15)
        if result.get("editor_open") is not True:
            raise RuntimeError(result.get("editor_error", "Worker did not open a native editor"))
        until = min(worker.deadline, time.perf_counter() + 3)
        while visible_editor_count(worker.child.pid) == 0:
            if time.perf_counter() >= until:
                raise RuntimeError("Worker reports an editor, but no visible native window was found")
            time.sleep(0.05)

    zero_input = bytes(frames * inputs * 4)
    read_pcm = struct.Struct(f"<{frames * outputs}f")
    period = frames / rate
    worker_times, host_times, start_delays = [], [], []
    missed_periods = scheduled_deadlines_missed = 0
    peak = energy = 0.0
    active_blocks = 0
    audio_hash = hashlib.sha256()
    total = args.warmup_blocks + args.blocks
    note_off = frames * (args.warmup_blocks + 3 * args.blocks // 4) + frames // 2
    next_slot = time.perf_counter()
    for block in range(total):
        events = notes_for_block(block * frames, frames, 0, note_off)
        wait = next_slot - time.perf_counter()
        if wait > 0 and not args.unpaced:
            time.sleep(wait)
        block_start = time.perf_counter()
        delay = max(0.0, block_start - next_slot) if not args.unpaced else 0.0
        skipped = int(delay // period)
        next_slot += (skipped + 1) * period
        result, audio, elapsed = worker.request("process", frames=frames, midi=events, pcm=zero_input)
        finished = time.perf_counter()
        seconds = result.get("process_seconds")
        if (type(seconds) not in (int, float) or not math.isfinite(seconds) or seconds < 0
                or result.get("frames") != frames or result.get("channels") != outputs
                or len(audio) != read_pcm.size):
            raise ValueError(f"Invalid timing or PCM payload on block {block}")
        samples = read_pcm.unpack(audio)
        if not all(map(math.isfinite, samples)):
            raise ValueError(f"Nonfinite PCM on block {block}")
        if block < args.warmup_blocks:
            continue
        worker_times.append(seconds)
        host_times.append(elapsed)
        if not args.unpaced:
            start_delays.append(delay - skipped * period)
            scheduled_deadlines_missed += finished > next_slot
            missed_periods += skipped
        block_peak = max(map(abs, samples))
        peak = max(peak, block_peak)
        active_blocks += block_peak > SIGNAL_THRESHOLD
        energy += sum(sample * sample for sample in samples)
        audio_hash.update(audio)

    if active_blocks == 0:
        raise ValueError("The MIDI fixture produced silent PCM after warmup")
    if editor_open and visible_editor_count(worker.child.pid) == 0:
        raise RuntimeError("The native editor was closed or minimized during the benchmark")
    worker.close()
    return {
        "sample_rate": rate, "frames": frames, "editor_visible": editor_open,
        "warmup_blocks": args.warmup_blocks, "measured_blocks": args.blocks,
        "audio_period_ms": period * 1000,
        "startup_host_ms": startup * 1000, "editor_open_host_ms": None if editor_seconds is None else editor_seconds * 1000,
        "worker_processing": statistics(worker_times), "host_round_trip": statistics(host_times),
        "worker_over_period": sum(value > period for value in worker_times),
        "host_over_period": sum(value > period for value in host_times),
        "paced_start_lateness": statistics(start_delays) if start_delays else None,
        "paced_skipped_start_slots": missed_periods if start_delays else None,
        "paced_late_completions": scheduled_deadlines_missed if start_delays else None,
        "plugin": {key: meta.get(key) for key in (
            "architecture", "binary_sha256", "unique_id", "plugin_version",
            "inputs", "outputs", "is_instrument", "latency_frames", "native_editor_supported",
            "programs", "state_kind",
        )},
        "parameter_count": len(meta.get("parameters", [])),
        "returned_pcm": {
            "sample_count": args.blocks * frames * outputs,
            "non_silent_blocks": active_blocks, "peak": peak,
            "rms": math.sqrt(energy / (args.blocks * frames * outputs)),
            "sha256": audio_hash.hexdigest(),
        },
    }


def positive_integers(text):
    try:
        values = [int(value) for value in text.split(",")]
    except ValueError as error:
        raise argparse.ArgumentTypeError("Expected comma-separated integers") from error
    if not values or len(values) != len(set(values)):
        raise argparse.ArgumentTypeError("Values must be distinct")
    return values


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--plugin", type=Path, required=True, help="Same local VST2 instrument DLL for both workers")
    parser.add_argument("--python", type=Path, default=Path(sys.executable), help="Python matching the DLL bitness")
    parser.add_argument("--rust-worker", type=Path, required=True, help="Native Rust worker matching the DLL bitness")
    parser.add_argument("--rust-arg", action="append", default=[], help="Extra Rust worker argument, if needed")
    parser.add_argument("--editor", choices=["closed", "open", "both"], default="both")
    parser.add_argument("--frames", type=positive_integers, default=[64, 128, 256, 512])
    parser.add_argument("--rates", type=positive_integers, default=[48000])
    parser.add_argument("--blocks", type=int, default=128)
    parser.add_argument("--warmup-blocks", type=int, default=32)
    parser.add_argument("--unpaced", action="store_true", help="Measure serial throughput as well as request service times")
    parser.add_argument("--max-seconds", type=int, default=180, help="Total wall time budget before cleanup")
    parser.add_argument("--output", type=Path, required=True, help="New result JSON path")
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("This benchmark requires Windows")
    if not 1 <= len(args.frames) <= 8 or not all(16 <= value <= 2048 for value in args.frames):
        parser.error("Use one to eight block sizes of 16–2048 samples")
    if not 1 <= len(args.rates) <= 4 or not all(8000 <= value <= 192000 for value in args.rates):
        parser.error("Use one to four sample rates of 8000–192000 Hz")
    if not 32 <= args.blocks <= 1024 or not 8 <= args.warmup_blocks <= 256:
        parser.error("Use 32–1024 measured and 8–256 warmup blocks per case")
    modes = [False, True] if args.editor == "both" else [args.editor == "open"]
    paced_seconds = 2 * len(modes) * (args.blocks + args.warmup_blocks) * sum(args.frames) * sum(1 / r for r in args.rates)
    if not 10 <= args.max_seconds <= 600:
        parser.error("Use a wall time budget between 10 and 600 seconds")
    if not args.unpaced and paced_seconds >= args.max_seconds:
        parser.error("The paced audio alone exceeds the benchmark wall time budget")
    session = desktop_session()
    if True in modes and session == 0:
        parser.error("Editor tests require the logged-in Windows desktop session")
    args.plugin = args.plugin.resolve(strict=True)
    with args.plugin.open("rb") as file:
        digest = hashlib.file_digest(file, "sha256").hexdigest()
    commands = {
        "python": [str(args.python.resolve(strict=True)), "-c", PYTHON_ENTRY, str(WORKER_DIR / "worker.py")],
        "rust": [str(args.rust_worker.resolve(strict=True)), *args.rust_arg],
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    report = {
        "host": {"os": platform.platform(), "python": platform.python_version(), "session": session},
        "dll_sha256": digest, "schedule": "unpaced" if args.unpaced else "paced",
        "notes": NOTES, "wall_limit_seconds": args.max_seconds,
        "backends": list(commands), "results": [], "errors": [],
        "scope": (
            "Instrument PCM returned to the benchmark over the production worker framing. "
            "Host round trip includes the benchmark's pipe service thread. The benchmark does not start "
            "the Mirror engine, submit PCM to an audio device, or establish hardware xrun performance. "
            "A visible editor is verified at case boundaries without simulated user interaction."
        ),
    }
    comparable = defaultdict(dict)
    deadline = time.perf_counter() + args.max_seconds
    with args.output.open("x", encoding="utf-8") as output:
        try:
            for editor_open in modes:
                for rate in args.rates:
                    for frames in args.frames:
                        for name, command in commands.items():
                            label = f"{name}-{rate}-{frames}-editor-{'open' if editor_open else 'closed'}"
                            log = args.output.with_name(f"{args.output.stem}-{label}.stderr.log")
                            try:
                                if time.perf_counter() >= deadline:
                                    raise TimeoutError("Benchmark wall time limit reached")
                                with log.open("xb") as stderr, PipeWorker(command, stderr, deadline) as worker:
                                    result = benchmark(worker, args, rate, frames, editor_open, digest)
                                result["backend"] = name
                                result["stderr_log"] = log.name
                                report["results"].append(result)
                                comparable[(rate, frames, editor_open)][name] = result
                                print(
                                    f"{label}: worker p99 {result['worker_processing']['p99_ms']:.3f} ms, "
                                    f"host p99 {result['host_round_trip']['p99_ms']:.3f} ms, "
                                    f"host over period {result['host_over_period']}/{args.blocks}, "
                                    f"PCM peak {result['returned_pcm']['peak']:.5f}", flush=True,
                                )
                            except Exception as error:
                                report["errors"].append({"case": label, "error": str(error), "stderr_log": log.name})
                                print(f"{label}: {error}", file=sys.stderr, flush=True)
                                # A failed control exchange invalidates this run. The
                                # partial report is enough to diagnose the first failure.
                                return 1
            for key, pair in comparable.items():
                python, rust = pair["python"], pair["rust"]
                if python["plugin"] != rust["plugin"] or python["parameter_count"] != rust["parameter_count"]:
                    report["errors"].append({"case": key, "error": "Plug-in metadata differs across the two workers"})
            return int(bool(report["errors"]))
        finally:
            json.dump(report, output, indent=2, allow_nan=False)
            output.write("\n")
            print(f"Report written to {args.output}", flush=True)


if __name__ == "__main__":
    raise SystemExit(main())
