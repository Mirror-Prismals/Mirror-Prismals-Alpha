// Offline-only extraction of Cardinal's Sample Galaxy default ambient population.
// Source: Salamander137/BaseSystem/SampleGalaxySystem.cpp, semanticArmAngle,
// semanticArmPosition, stellarContinuum and generateAmbientParticles.
// The source functions below retain their original expressions and RNG ordering.
// Built with libc++ for the reference population; never run by application startup.
#include <glm/glm.hpp>
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <fstream>
#include <iomanip>
#include <iostream>
#include <limits>
#include <random>
#include <stdexcept>
#include <vector>

#ifndef _LIBCPP_VERSION
#error "Use libc++ to preserve the Cardinal reference random distributions."
#endif

namespace {
constexpr float kPi = 3.14159265358979323846f;
struct BaseSystem {};
struct SampleGalaxyParticle { glm::vec3 position; float size; glm::vec3 color; float seed; };
struct SampleGalaxyContext { std::vector<SampleGalaxyParticle> ambientParticles; };
struct GalaxyParticleInstance { glm::vec3 position; glm::vec3 color; glm::vec4 style; glm::vec4 detail; };
struct GalaxyGpuState {
    glm::vec3 oldLight, youngLight;
    std::vector<GalaxyParticleInstance> ambientInstances;
    int luminousCount = 0;
    bool ambientUploaded = false;
};
GalaxyGpuState g_galaxyGpu;
float registryFloat(const BaseSystem&, const char*, float fallback) { return fallback; }
    float semanticArmAngle(float t, int arm, float offset = 0.0f) {
        // Same phase as SampleGalaxyModel.wgsl. Labels, picking, stellar
        // associations and the volume all inhabit these five logarithmic ridges.
        const float r = std::max(0.36f, 0.36f + t * 5.28f);
        return static_cast<float>(std::clamp(arm, 0, 4)) * (2.0f * kPi / 5.0f)
             + std::log(r / 0.36f) / std::tan(21.0f * kPi / 180.0f)
             + 0.035f * std::sin(r * 5.1f) + 0.016f * std::sin(r * 12.7f) + offset;
    }

    glm::vec3 semanticArmPosition(float t, int arm, float offset = 0.0f, float y = 0.0f) {
        const float radius = 0.36f + t * 5.28f;
        const float angle = semanticArmAngle(t, arm, offset);
        return {radius * std::cos(angle), y, radius * std::sin(angle)};
    }

    // Continuum approximation: integrate Planck spectra through the Wyman,
    // Sloan & Shirley (JCGT 2013) CIE fits, then convert XYZ to linear sRGB.
    // The population mixtures below are an inexpensive spectral surrogate,
    // not a claim to run stellar evolution / BC03 synthesis at runtime.
    glm::vec3 stellarContinuum(float temperature) {
        auto lobe = [](float wavelength, float center, float left, float right) {
            const float x = (wavelength - center) * (wavelength < center ? left : right);
            return std::exp(-0.5f * x * x);
        };
        glm::vec3 xyz(0.0f);
        for (int nm = 380; nm <= 780; nm += 5) {
            const float w = static_cast<float>(nm);
            const float energy = std::pow(560.0f / w, 5.0f)
                               / std::expm1(1.4387769e7f / (w * temperature));
            const float x = 0.362f * lobe(w, 442.0f, 0.0624f, 0.0374f)
                          +1.056f * lobe(w, 599.8f, 0.0264f, 0.0323f)
                          -0.065f * lobe(w, 501.1f, 0.0490f, 0.0382f);
            const float y = 0.821f * lobe(w, 568.8f, 0.0213f, 0.0247f)
                          +0.286f * lobe(w, 530.9f, 0.0613f, 0.0322f);
            const float z = 1.217f * lobe(w, 437.0f, 0.0845f, 0.0278f)
                          +0.681f * lobe(w, 459.0f, 0.0385f, 0.0725f);
            xyz += energy * glm::vec3(x, y, z);
        }
        glm::vec3 rgb(3.2406f*xyz.x -1.5372f*xyz.y -0.4986f*xyz.z,
                     -0.9689f*xyz.x +1.8758f*xyz.y +0.0415f*xyz.z,
                      0.0557f*xyz.x -0.2040f*xyz.y +1.0570f*xyz.z);
        rgb = glm::max(rgb, glm::vec3(0.0f));
        return rgb / std::max(0.001f, glm::dot(rgb, glm::vec3(0.2126f,0.7152f,0.0722f)));
    }

    void generateAmbientParticles(SampleGalaxyContext& context, int count, const BaseSystem& baseSystem) {
        context.ambientParticles.clear();
        auto& gpu = g_galaxyGpu;
        gpu.ambientInstances.clear();
        const int starCount = std::max(1000, count);
        gpu.ambientInstances.reserve(static_cast<size_t>(starCount));
        context.ambientParticles.reserve(static_cast<size_t>(starCount));
        const float bulgeScale = std::clamp(registryFloat(baseSystem, "SampleGalaxyBulgeSize", 1.0f), 0.55f, 1.8f);
        std::mt19937 rng(1337);
        std::uniform_real_distribution<float> uniform(0.00001f, 0.99999f);
        std::normal_distribution<float> normal(0.0f, 1.0f);
        auto unit = [&]() { return uniform(rng); };
        auto height = [&](float scale) { return scale * std::atanh(2.0f * unit() - 1.0f); };
        auto radius = [&](float scale) {
            float r;
            do { r = -scale * std::log(unit() * unit()); } while (r > 5.8f);
            return r;
        };

        const glm::vec3 oldSpectrum = 0.32f*stellarContinuum(4400.0f)
                                   +0.53f*stellarContinuum(5800.0f)
                                   +0.15f*stellarContinuum(7600.0f);
        const glm::vec3 youngSpectrum = 0.18f*stellarContinuum(6500.0f)
                                     +0.42f*stellarContinuum(11000.0f)
                                     +0.40f*stellarContinuum(22000.0f);
        // A common photographic white balance keeps the old disk pearl.
        const glm::vec3 balance = glm::vec3(1.015f, 1.0f, 0.975f) / oldSpectrum;
        gpu.oldLight = oldSpectrum * balance;
        gpu.youngLight = glm::mix(glm::vec3(1.0f), youngSpectrum * balance, 0.78f);
        std::array<glm::vec3, 64> spectra;
        for (size_t i = 0; i < spectra.size(); ++i) {
            const float temperature = 4000.0f * std::pow(6.0f, static_cast<float>(i) / 63.0f);
            spectra[i] = glm::mix(glm::vec3(1.0f), stellarContinuum(temperature) * balance, 0.74f);
        }

        // Tabulate 4*pi*r^2*rho for the deprojected Sersic bulge, n=1.7.
        std::array<float, 513> bulgeCdf{};
        for (size_t i = 1; i < bulgeCdf.size(); ++i) {
            const float r = 2.0f * (static_cast<float>(i)-0.5f) / 512.0f;
            const float x = r / (0.30f * bulgeScale);
            const float density = std::pow(x, -0.6606f) * std::exp(-3.073f * std::pow(x, 1.0f/1.7f));
            bulgeCdf[i] = bulgeCdf[i-1] + r*r*density;
        }
        struct Association { glm::vec3 position; float spread; };
        std::array<Association, 180> associations;
        for (size_t i = 0; i < associations.size(); ++i) {
            const float t = 0.16f + 0.80f * unit();
            associations[i] = {semanticArmPosition(t, static_cast<int>(i%5), 0.032f, height(0.032f)),
                               0.016f + 0.058f * unit()};
        }
        // Fixed total luminosity as the instance budget changes. Smooth light
        // represents unresolved stars; this is a separate small granularity budget.
        const float fluxBudget = 42000.0f / static_cast<float>(starCount);
        for (int i = 0; i < starCount; ++i) {
            const float population = unit();
            glm::vec3 position(0.0f);
            float material = 0.0f;
            int spectrum = 8;
            float size = 0.15f + 0.22f * unit();
            float flux = (0.045f + 0.22f * std::pow(unit(), 3.0f)) * fluxBudget;
            if (population < 0.035f) {
                // Non-rotating remote field, projected with the same camera.
                const float angle = unit()*2.0f*kPi;
                const float r = 7.2f + 6.0f*unit();
                position = {r*std::cos(angle), (unit()-0.5f)*9.0f, r*std::sin(angle)};
                material = 6.0f;
                spectrum = static_cast<int>(unit()*45.0f);
                flux *= 0.45f;
            } else if (population < 0.14f) {
                const float target = unit()*bulgeCdf.back();
                const size_t bin = static_cast<size_t>(std::lower_bound(bulgeCdf.begin(), bulgeCdf.end(), target)-bulgeCdf.begin());
                const float previous = bulgeCdf[bin-1];
                const float fraction = (target-previous)/std::max(1e-12f,bulgeCdf[bin]-previous);
                const float r = 2.0f*(static_cast<float>(bin-1)+fraction)/512.0f;
                const float y = 2.0f*unit()-1.0f;
                const float a = unit()*2.0f*kPi;
                const float planar = r*std::sqrt(1.0f-y*y);
                position = {planar*std::cos(a), r*y/1.35f, planar*std::sin(a)};
                spectrum = 4+static_cast<int>(unit()*18.0f);
                flux *= 0.55f;
            } else if (population < 0.57f) {
                const float r = radius(1.4f);
                const float a = unit()*2.0f*kPi;
                position = {r*std::cos(a), height(0.13f), r*std::sin(a)};
                spectrum = 4+static_cast<int>(unit()*25.0f);
            } else if (population < 0.85f) {
                const float r = 0.65f + radius(1.65f)*0.85f;
                const float t = (r-0.36f)/5.28f;
                const int arm = i%5;
                const float branch = unit()<0.18f ? 0.10f*std::sin(r*4.2f) : 0.0f;
                position = semanticArmPosition(t, arm, 0.032f + normal(rng)*0.055f + branch, height(0.048f));
                spectrum = 24+static_cast<int>(unit()*39.0f);
                flux *= 1.20f;
            } else if (population < 0.98f) {
                const auto& association = associations[static_cast<size_t>(i)%associations.size()];
                position = association.position + glm::vec3(normal(rng),normal(rng)*0.4f,normal(rng))*association.spread;
                spectrum = 32+static_cast<int>(unit()*31.0f);
                flux *= 1.9f;
                size *= 1.15f;
                if (i%97 == 0) { material = 10.0f; size = 0.80f; flux *= 5.0f; }
            } else {
                const float r = 1.8f+4.2f*unit();
                const float a = unit()*2.0f*kPi;
                position = {r*std::cos(a), normal(rng)*0.7f, r*std::sin(a)};
                spectrum = 3+static_cast<int>(unit()*18.0f);
                flux *= 0.35f;
            }
            const glm::vec3 color = spectra[static_cast<size_t>(std::clamp(spectrum,0,63))];
            const float seed = unit();
            gpu.ambientInstances.push_back({position,color,{size,seed,material,flux},glm::vec4(0.0f)});
            context.ambientParticles.push_back({position,size,color,seed});
        }
        gpu.luminousCount = static_cast<int>(gpu.ambientInstances.size());
        gpu.ambientUploaded = false;
    }


void writeFloat(std::ofstream& stream, float value) {
    if (!std::isfinite(value)) throw std::runtime_error("Nonfinite particle value");
    static_assert(sizeof(float) == sizeof(uint32_t), "32-bit IEEE-754 float required");
    static_assert(std::numeric_limits<float>::is_iec559, "IEEE-754 float required");
    uint32_t bits;
    std::memcpy(&bits, &value, sizeof(bits));
    const char bytes[] = {static_cast<char>(bits), static_cast<char>(bits >> 8),
                          static_cast<char>(bits >> 16), static_cast<char>(bits >> 24)};
    stream.write(bytes, sizeof(bytes));
}
void printVector(glm::vec3 value) {
    std::cout << '[' << value.x << ',' << value.y << ',' << value.z << ']';
}
}
int main(int argc, char** argv) {
    try {
        if (argc != 2) throw std::runtime_error("usage: generate_sample_galaxy OUTPUT.bin");
        SampleGalaxyContext context;
        generateAmbientParticles(context, 42000, BaseSystem{});
        std::ofstream output(argv[1], std::ios::binary | std::ios::trunc);
        if (!output) throw std::runtime_error("Cannot open output");
        for (const auto& particle : g_galaxyGpu.ambientInstances) {
            for (int i=0; i<3; ++i) writeFloat(output, particle.position[i]);
            for (int i=0; i<3; ++i) writeFloat(output, particle.color[i]);
            for (int i=0; i<4; ++i) writeFloat(output, particle.style[i]);
            for (int i=0; i<4; ++i) writeFloat(output, particle.detail[i]);
        }
        output.close();
        if (!output) throw std::runtime_error("Could not write complete output");
        std::cout << std::setprecision(std::numeric_limits<float>::max_digits10);
        std::cout << "{\"count\":" << g_galaxyGpu.ambientInstances.size() << ",\"old_light\":";
        printVector(g_galaxyGpu.oldLight);
        std::cout << ",\"young_light\":";
        printVector(g_galaxyGpu.youngLight);
        std::cout << "}\n";
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n';
        return 1;
    }
}
