#pragma once
#include <cstdint>

// Shared by native implementation and diagnostics; Rust declares the same ABI.
extern "C" void* ww_plugins_create();
extern "C" void ww_plugins_destroy(void*);
// Preparation-thread detector staging; samples are copied before processing.
extern "C" bool ww_plugins_stage_sidechain(void*, uint64_t, const float*, int);
extern "C" const char* ww_plugins_command(void*, const char*);
// Preparation-thread parameter route: no controller/UI or JSON calls.
extern "C" bool ww_plugins_automate(void*, uint64_t, uint32_t, double);
// Begin a held automation snapshot from authored values, without resetting DSP.
extern "C" bool ww_plugins_reset_stock_automation(void*, const char*);
extern "C" bool ww_plugins_process(void*, const char*, float*, float*, int,
    double, int64_t, double, double, int, int, const float*);
extern "C" bool ww_plugins_process_timeline(void*, const char*, float*, float*, int,
    double, int64_t, double, double, int, int, const float*, int);
extern "C" bool ww_plugins_process_chain_timeline(void*, const char*, float*, float*, int,
    double, int64_t, double, double, int, int, const float*, const char*, int);

// Five doubles per tuned voice: stable ID, anchor key, cents, velocity, onset.
extern "C" bool ww_plugins_process_tuned_timeline(void*, const char*, float*, float*, int,
    double, int64_t, double, double, int, int, const float*, int, const double*, int);

// Standard channel-1 pitch bend in semitones, +/-2; independent of note tuning.
extern "C" bool ww_plugins_process_bent_timeline(void*, const char*, float*, float*, int,
    double, int64_t, double, double, int, int, const float*, int, const double*, int, double);

// Cached latency, including all inserts in the selected chain. Caller owns the graph lock.
extern "C" uint64_t ww_plugins_latency_frames(void*, const char*, const char*);
extern "C" bool ww_plugins_process_chain_timeline_compensated(void*, const char*, float*, float*, int,
    double, int64_t, double, double, int, int, const float*, const char*, int, uint64_t);
extern "C" bool ww_plugins_process_bent_timeline_compensated(void*, const char*, float*, float*, int,
    double, int64_t, double, double, int, int, const float*, int, const double*, int, double, uint64_t);

// Exact per-insert map: six doubles per row, keyed by cumulative upstream frames:
// [latency, project sample, tempo, quarter position, numerator, denominator].
extern "C" bool ww_plugins_process_chain_timeline_mapped(void*, const char*, float*, float*, int,
    double, int64_t, double, double, int, int, const float*, const char*, int, uint64_t, const double*, int);
extern "C" bool ww_plugins_process_bent_timeline_mapped(void*, const char*, float*, float*, int,
    double, int64_t, double, double, int, int, const float*, int, const double*, int, double, uint64_t, const double*, int, int);
