#!/usr/bin/env python3
"""Serial, bounded Mirror game comparisons without changing player preferences.

FPS measures complete application loops, not physical display scanout. The final
loop exits before simulation update and is retained in the raw report but excluded
from the measured window. Reference mode selects the retained implementations;
it does not change scene content, resolution, simulation or shader quality.
"""
from pathlib import Path
import argparse
import hashlib
import json
import math
import os
import plistlib
import statistics
import subprocess
import time

from checked_process import run_checked

ROOT = Path(__file__).resolve().parents[1]
REFERENCE_FLAGS = {'WORMWOOD_SCENE_EARLY_DEPTH': '0',
                   'WORMWOOD_WATER_EXPOSURE_MEMO': '0',
                   'WORMWOOD_WATER_SAMPLE_REUSE': '0'}
EXPECTED_DIMENSIONS = [1920, 1200]


def read(path):
    return json.loads(path.read_text()) if path.is_file() else None


def digest(path):
    with path.open('rb') as source:
        return hashlib.file_digest(source, 'sha256').hexdigest()


def load_snapshot():
    result = {}
    try:
        result['load_average_1_5_15_minutes'] = list(os.getloadavg())
    except OSError as error:
        result['load_average_unavailable'] = str(error)
    try:
        process = subprocess.run(['ps', '-axww', '-o', 'comm=,pcpu='], text=True,
                                 capture_output=True, timeout=5, check=True)
        selected = {}
        for line in process.stdout.splitlines():
            fields = line.rsplit(None, 1)
            if len(fields) != 2:
                continue
            name = Path(fields[0]).name
            if name not in ('rustc', 'clang', 'swift-frontend') and 'wormwood' not in name.lower():
                continue
            cpu = float(fields[1])
            if cpu <= 0:
                continue
            aggregate = selected.setdefault(name, {'active_processes': 0, 'cpu_percent': 0.0})
            aggregate['active_processes'] += 1
            aggregate['cpu_percent'] += cpu
        result['active_compiler_and_wormwood_processes'] = selected
        result['scope'] = 'Wide ps command names avoid macOS truncation; snapshot aggregates by executable basename only. CPU percentages are ps observations, not benchmark-window usage.'
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        result['process_snapshot_unavailable'] = str(error)
    return result


def identity(binary, assets):
    paths = []
    for name in ('Procedures/Shaders', 'Procedures/Atmosphere', 'Systems'):
        paths.extend(p for p in (assets / name).rglob('*') if p.is_file())
    for name in ('BaseSystem/registry.json', 'BaseSystem/circuit_breaker.json',
                 'Mods/enabled.json', 'Project.json'):
        if (assets / name).is_file():
            paths.append(assets / name)
    return {'binary_sha256': digest(binary),
            'shader_and_contract_sha256': {str(p.relative_to(assets)): digest(p)
                                           for p in sorted(set(paths))}}


def metrics(values):
    values = sorted(values)
    if not values or any(type(v) not in (int, float) or not math.isfinite(v) or v < 0
                         for v in values):
        raise ValueError('Missing, nonfinite or negative timing samples')
    percentile = lambda fraction: values[math.ceil(len(values) * fraction) - 1]
    return {'count': len(values), 'mean_ms': statistics.fmean(values),
            'p50_ms': percentile(.5), 'p95_ms': percentile(.95),
            'p99_ms': percentile(.99), 'worst_ms': values[-1]}


def ppm_dimensions(path):
    if not path.is_file():
        return None
    with path.open('rb') as source:
        tokens = []
        while len(tokens) < 4:
            line = source.readline()
            if not line:
                raise ValueError('Truncated PPM header')
            tokens.extend(line.split(b'#', 1)[0].split())
        if tokens[0] != b'P6' or tokens[3] != b'255':
            raise ValueError('Expected P6 RGB8 capture')
        return [int(tokens[1]), int(tokens[2])]


def summarize(destination, frames, warmup, returncode, timed_out=False):
    """Keep performance coverage independent of gameplay/audio validation."""
    timing = read(destination / 'game-frame-timing.json') or {}
    native = read(destination / 'interactive-WebGPU.json') or {}
    gpu = read(destination / 'performance-gpu-WebGPU-GameGraphics.json') or {}
    errors = []
    rows = timing.get('frames', [])
    if timing.get('dropped_frames') != 0:
        errors.append('Timing ring dropped frames or report missing')
    if len(rows) != frames or any(len(row) != 7 for row in rows):
        errors.append('Expected exactly the requested seven-column timing rows')
        rows = []
    if rows and [row[0] for row in rows] != list(range(1, frames + 1)):
        errors.append('Timing frame sequence is interrupted or duplicated')
    # ApplicationSystem returns on the frame limit before updating that final
    # frame. Requiring it to be active would reject every successful finite run.
    measured = [row for row in rows if warmup < row[0] < frames]
    if len(measured) != frames - warmup - 1:
        errors.append('Incomplete post-warmup measurement window')
    if any(row[4] is not True or row[5] is not True for row in rows[:-1]):
        errors.append('Run contains paused, suspended or undrawn frames before its terminal frame')
    if native.get('frames') != frames or native.get('combined_workstation') is not None:
        errors.append('Native run ended early or entered the workstation')
    dimensions = ppm_dimensions(destination / 'triangle-WebGPU.ppm')
    if dimensions != EXPECTED_DIMENSIONS:
        errors.append('Capture dimensions differ from 1920x1200')
    samples = gpu.get('samples', [])
    gpu_complete = (gpu.get('supported') is True
                    and gpu.get('method') == 'async_timestamp'
                    and gpu.get('cpu_time_substituted') is False
                    and gpu.get('incomplete_samples') == 0
                    and gpu.get('samples_truncated') is False
                    and gpu.get('submitted_frames') == gpu.get('completed_samples') == len(samples)
                    and len(samples) >= frames - 1)
    if not gpu_complete:
        errors.append('Incomplete GPU query coverage')
    if timed_out:
        errors.append('Process exceeded its deadline')
    result = {'performance_complete': False, 'coverage_errors': errors,
              'dimensions': dimensions, 'requested_frames': frames,
              'warmup_frames': warmup, 'terminal_frame_excluded': True,
              'measured_frames': len(measured), 'gpu_complete': gpu_complete,
              'gpu_scope': 'All completed GameGraphics draws including startup/warmup; not a post-warmup subset.',
              'gpu_counts': {key: gpu.get(key) for key in
                             ('submitted_frames', 'completed_samples', 'incomplete_samples')},
              'validation': {'process_returncode': returncode,
                             'process_completed_successfully': returncode == 0 and not timed_out,
                             'entities_remaining': native.get('entities_remaining'),
                             'environment_audio': native.get('environment_audio'),
                             'note': 'Lifetime audio counters include startup and cleanup; not measured-window deltas.'},
              'scene_preparation': timing.get('scene_preparation')}
    log_path = destination / 'native.log'
    if returncode != 0 and log_path.is_file():
        failures = [line for line in log_path.read_text(errors='replace').splitlines()
                    if line.startswith('Wormwood:')]
        result['validation']['failure_summary'] = failures[-1][:1024] if failures else 'See native.log'
    if native.get('entities_remaining') != 0:
        result['validation']['cleanup_complete'] = False
    else:
        result['validation']['cleanup_complete'] = True
    result['validation']['complete'] = (result['validation']['process_completed_successfully']
                                        and result['validation']['cleanup_complete'])
    if measured:
        try:
            result['loop'] = metrics([row[1] for row in measured])
            if result['loop']['mean_ms'] <= 0:
                raise ValueError('Nonpositive complete loop interval')
            result['loop_fps'] = 1000 / result['loop']['mean_ms']
            seconds = sum(row[1] for row in measured) / 1000
            # Compare with the preceding raw frame, including the warmup
            # boundary, so the first measured frame is not assumed fresh.
            fresh = sum(rows[int(row[0]) - 2][6] != row[6] for row in measured)
            result['measured_seconds'] = seconds
            result['fresh_scene_frames'] = fresh
            result['fresh_scene_fps'] = fresh / seconds
            result['pump'] = metrics([row[2] for row in measured])
            result['update'] = metrics([row[3] for row in measured])
            result['other_and_pacing'] = metrics([max(0, row[1] - row[2] - row[3]) for row in measured])
            if samples:
                result['gpu_all_session'] = metrics([sample['gpu_ms'] for sample in samples])
        except (ValueError, KeyError, TypeError) as error:
            errors.append(str(error))
    result['performance_complete'] = not errors
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--assets', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--workload', choices=('spawn', 'traversal'), default='spawn')
    parser.add_argument('--frames', type=int, default=1200)
    parser.add_argument('--warmup', type=int, default=120)
    parser.add_argument('--repeats', type=int, default=1)
    parser.add_argument('--cloud-divisor', type=int, choices=(1, 2, 4), default=1)
    parser.add_argument('--reference', action='store_true')
    parser.add_argument('--timeout', type=int, default=600)
    args = parser.parse_args()
    if not (3 <= args.frames <= 3600 and 1 <= args.warmup < args.frames - 1
            and 1 <= args.repeats <= 5 and 1 <= args.timeout <= 3600):
        parser.error('Require frames3..3600, warmup1..frames-2, repeats1..5, timeout1..3600')
    binary, assets, output = args.binary.resolve(), args.assets.resolve(), args.output.resolve()
    if not binary.is_file() or not (assets / 'Procedures/Shaders').is_dir():
        parser.error('Binary and EngineAssets/Procedures/Shaders must exist')
    output.mkdir(parents=True, exist_ok=False)
    initial = identity(binary, assets)
    report = {'schema': 1, 'status': 'running', 'binary': str(binary), 'assets': str(assets),
              'workload': args.workload, 'reference': args.reference,
              'request': {'frames': args.frames, 'warmup': args.warmup, 'repeats': args.repeats,
                          'cloud_divisor': args.cloud_divisor},
              'initial_identity': initial, 'runs': [],
              'limits': ['Application-loop FPS and scene-publication FPS, not physical scanout or input latency.',
                         'Windowed 960x600 points with native Retina backing; reject captures other than 1920x1200.',
                         f'Cloud divisor {args.cloud_divisor}; isolated default audio/workstation settings; no user preferences changed.',
                         'Spawn uses wall-clock simulation; traversal uses the existing fixed 1/60s diagnostic route.',
                         'Final frame exits before simulation update and is excluded.',
                         'No thermal steady-state or exclusive hardware claim.']}

    def save():
        temporary = output / 'report.json.tmp'
        temporary.write_text(json.dumps(report, indent=2) + '\n')
        temporary.replace(output / 'report.json')

    save()
    for repeat in range(1, args.repeats + 1):
        destination = output / f'{repeat}-{args.workload}'
        destination.mkdir()
        preferences = destination / 'preferences'
        preferences.mkdir()
        (preferences / 'graphics.plist').write_bytes(plistlib.dumps({'cloudDivisor': args.cloud_divisor, 'nativePixels': True}))
        env = {key: value for key, value in os.environ.items()
               if not key.startswith(('WORMWOOD_', 'MIRROR_'))}
        env.update(WORMWOOD_ASSET_ROOT=str(assets), WORMWOOD_OUTPUT_ROOT=str(destination),
                   WORMWOOD_SETTINGS_PATH=str(preferences / 'workstation-settings.json'),
                   WORMWOOD_SETTINGS_DIRECTORY=str(preferences), WORMWOOD_FULLSCREEN='0',
                   WORMWOOD_GAME_WINDOW='1', WORMWOOD_PERFORMANCE='1', WORMWOOD_GAME_FRAME_TIMING='1')
        command = [str(binary), '--interactive', 'planet_surface', 'WebGPU']
        if args.workload == 'traversal':
            command.append('--verify-session')
            env['WORMWOOD_GAME_REPLAY'] = 'area-soak'
        command.extend(['--close-after-frames', str(args.frames)])
        if args.reference:
            env.update(REFERENCE_FLAGS)
        run = {'repeat': repeat, 'command': command, 'output': str(destination),
               'environment': {key: value for key, value in env.items() if key.startswith('WORMWOOD_')},
               'identity_before': identity(binary, assets)}
        report['runs'].append(run)
        save()
        if run['identity_before'] != initial:
            run['error'] = 'Binary, shaders or contracts changed before launch'
            break
        print(f'{repeat}/{args.repeats}: {args.workload}, reference={args.reference}', flush=True)
        run['load_before'] = load_snapshot()
        started = time.monotonic()
        returncode, timed_out = 0, False
        try:
            run_checked(command, cwd=ROOT, env=env, log=destination / 'native.log', timeout=args.timeout)
        except subprocess.CalledProcessError as error:
            returncode = error.returncode
        except subprocess.TimeoutExpired as error:
            returncode, timed_out = None, True
            run['process_error'] = str(error)
        except OSError as error:
            returncode = None
            run['process_error'] = str(error)
        run['process_seconds'] = time.monotonic() - started
        run['load_after'] = load_snapshot()
        run['returncode'] = returncode
        run['timed_out'] = timed_out
        run['identity_after'] = identity(binary, assets)
        run['identity_unchanged'] = run['identity_before'] == run['identity_after'] == initial
        try:
            run['measurement'] = summarize(destination, args.frames, args.warmup, returncode, timed_out)
            if not run['identity_unchanged']:
                run['measurement']['coverage_errors'].append('Binary, shaders or contracts changed during execution')
                run['measurement']['performance_complete'] = False
        except (ValueError, TypeError, KeyError, IndexError) as error:
            run['measurement'] = {'performance_complete': False, 'coverage_errors': [str(error)]}
        print(json.dumps({'repeat': repeat, 'returncode': returncode,
                          'performance_complete': run['measurement']['performance_complete'],
                          'loop_fps': run['measurement'].get('loop_fps'),
                          'fresh_scene_fps': run['measurement'].get('fresh_scene_fps')}), flush=True)
        save()
        if not run['identity_unchanged']:
            break
    measurements = [run.get('measurement', {}) for run in report['runs']]
    performance_complete = (len(measurements) == args.repeats
                            and all(m.get('performance_complete') for m in measurements))
    validation_complete = (len(measurements) == args.repeats
                           and all(m.get('validation', {}).get('complete') for m in measurements))
    report.update(performance_complete=performance_complete, validation_complete=validation_complete,
                  status=('complete' if performance_complete and validation_complete else
                          'performance_complete_validation_failed' if performance_complete else 'incomplete'))
    if performance_complete:
        report['summary'] = {key: {'min': min(m[key] for m in measurements),
                                   'median': statistics.median(m[key] for m in measurements),
                                   'max': max(m[key] for m in measurements)}
                             for key in ('loop_fps', 'fresh_scene_fps')}
    save()
    print(json.dumps({'status': report['status'], 'report': str(output / 'report.json')}), flush=True)
    return 0 if performance_complete and validation_complete else 1


if __name__ == '__main__':
    raise SystemExit(main())
