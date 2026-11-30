// Reproducible native EQ benchmark. Build this same file against each source
// snapshot; benchmark_stock_eq.py records commands, hashes and paired runs.
// Timings include parameter application and processing, exclude signal creation,
// warmup, checksums and optional waveform writes. No device or GUI is involved.
#include "StockEq.h"
#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <ctime>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <string>
#include <vector>

using namespace LShapingSystemLogic;
using Clock = std::chrono::steady_clock;

namespace {
constexpr double pi = 3.14159265358979323846;
constexpr int eventFrames = 128;
struct Options {
    int rate = 48000, frames = 524288, block = 128;
    bool moving = false;
    std::string dump;
};
int integer(const std::string& text) {
    size_t end = 0;
    const int result = std::stoi(text, &end);
    if (end != text.size()) throw std::runtime_error("Invalid integer argument");
    return result;
}
Options options(int argc, char** argv) {
    Options o;
    for (int i = 1; i < argc; i += 2) {
        if (i + 1 == argc) throw std::runtime_error("Every option needs a value");
        const std::string key = argv[i], value = argv[i + 1];
        if (key == "--rate") o.rate = integer(value);
        else if (key == "--frames") o.frames = integer(value);
        else if (key == "--block") o.block = integer(value);
        else if (key == "--mode") {
            if (value != "settled" && value != "moving") throw std::runtime_error("Invalid mode");
            o.moving = value == "moving";
        } else if (key == "--dump") o.dump = value;
        else throw std::runtime_error("Unknown option: " + key);
    }
    if (o.rate < 8000 || o.rate > 384000 || o.frames < 1 || o.frames > 16777216
        || o.block < 1 || o.block > 8192) throw std::runtime_error("Argument outside benchmark limits");
    return o;
}
void initial(LShapingTrackState& s) {
    s.gainDb = 6;
    s.bands[0].frequencyHz = 180;
    s.bands[1].frequencyHz = 16000;
    s.bands[0].slopeDbOct = 48;
    s.bands[1].slopeDbOct = 48;
}
void automate(LShapingTrackState& s, int event) {
    static constexpr int slopes[] = {6, 12, 18, 24, 30, 36, 48};
    s.gainDb = float(18 * std::sin(event * .13));
    s.bands[0].frequencyHz = float(20 * std::pow(50, (1 + std::sin(event * .021)) * .5));
    s.bands[1].frequencyHz = float(4000 + 15000 * (1 + std::sin(event * .017)) * .5);
    s.bands[0].slopeDbOct = slopes[(event / 7) % 7];
    s.bands[1].slopeDbOct = slopes[(event / 11 + 3) % 7];
    s.bypassed = event % 97 == 96;
}
} // namespace

int main(int argc, char** argv) try {
    const auto o = options(argc, argv);
    LShapingTrackState s;
    initial(s);
    std::vector<float> left(o.frames), right(o.frames);
    for (int i = 0; i < o.frames; ++i) {
        const double t = double(i) / o.rate;
        left[i] = float(.08 * std::sin(2*pi*31*t) + .03 * std::sin(2*pi*997*t)
                        + .01 * std::cos(2*pi*17903*t));
        right[i] = float(.07 * std::cos(2*pi*67*t) - .02 * std::sin(2*pi*4093*t)
                         + .01 * std::sin(2*pi*15437*t));
    }
    float warmLeft[eventFrames]{}, warmRight[eventFrames]{};
    const auto initWall = Clock::now();
    const auto initCpu = std::clock();
    ProcessStereo(s, warmLeft, warmRight, eventFrames, float(o.rate), ProcessingPath::Realtime);
    const double initializationCpu = double(std::clock() - initCpu) / CLOCKS_PER_SEC;
    const double initializationWall = std::chrono::duration<double>(Clock::now() - initWall).count();
    for (int i = 0; i < 31; ++i)
        ProcessStereo(s, warmLeft, warmRight, eventFrames, float(o.rate), ProcessingPath::Realtime);

    const auto wallStart = Clock::now();
    const auto cpuStart = std::clock();
    for (int offset = 0; offset < o.frames;) {
        if (o.moving && offset % eventFrames == 0) automate(s, offset / eventFrames);
        int count = std::min(o.block, o.frames - offset);
        // The event schedule is expressed in absolute samples. Arbitrary host
        // partitions must split at an event, as a sample-accurate host would.
        if (o.moving) count = std::min(count, eventFrames - offset % eventFrames);
        ProcessStereo(s, left.data() + offset, right.data() + offset, count,
                      float(o.rate), ProcessingPath::Realtime);
        offset += count;
    }
    const double cpuSeconds = double(std::clock() - cpuStart) / CLOCKS_PER_SEC;
    const double wallSeconds = std::chrono::duration<double>(Clock::now() - wallStart).count();
    double checksum = 0, power = 0, peak = 0;
    uint64_t hash = 14695981039346656037ULL;
    for (int i = 0; i < o.frames; ++i) for (float value : {left[i], right[i]}) {
        if (!std::isfinite(value)) throw std::runtime_error("Nonfinite benchmark output");
        checksum += value;
        power += double(value) * value;
        peak = std::max(peak, std::abs(double(value)));
        uint32_t bits;
        std::memcpy(&bits, &value, sizeof bits);
        for (int byte = 0; byte < 4; ++byte) {
            hash ^= (bits >> (8 * byte)) & 255;
            hash *= 1099511628211ULL;
        }
    }
    if (!o.dump.empty()) {
        std::ofstream out(o.dump, std::ios::binary);
        if (!out) throw std::runtime_error("Cannot open waveform output");
        for (int i = 0; i < o.frames; ++i) {
            out.write(reinterpret_cast<const char*>(&left[i]), sizeof(float));
            out.write(reinterpret_cast<const char*>(&right[i]), sizeof(float));
        }
        if (!out) throw std::runtime_error("Waveform output failed");
    }
    const double audioSeconds = double(o.frames) / o.rate;
    nlohmann::json result = {
        {"sample_rate", o.rate}, {"mode", o.moving ? "moving" : "settled"},
        {"frames", o.frames}, {"host_block", o.block}, {"event_frames", eventFrames},
        {"audio_seconds", audioSeconds}, {"cpu_seconds", cpuSeconds}, {"wall_seconds", wallSeconds},
        {"cpu_percent", 100 * cpuSeconds / audioSeconds},
        {"wall_percent", 100 * wallSeconds / audioSeconds},
        {"initialization_cpu_seconds", initializationCpu},
        {"initialization_wall_seconds", initializationWall},
        {"checksum", checksum}, {"rms", std::sqrt(power / (2 * o.frames))}, {"peak", peak},
        {"pcm_hash", std::to_string(hash)},
        {"invalid_coefficient_sets", s.realtime.invalidCoefficientSets},
        {"invalid_samples", s.realtime.invalidSamples}
    };
    std::cout << result.dump() << '\n';
    return s.realtime.invalidCoefficientSets || s.realtime.invalidSamples ? 2 : 0;
} catch (const std::exception& e) {
    std::cerr << "benchmark_stock_eq: " << e.what() << '\n';
    return 1;
}
