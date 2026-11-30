#pragma once

#include "Render/IRenderBackend.h"

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <vector>

namespace DawGrainTexture {

constexpr int kTextureSize = 1024;

inline float fract(float value) {
    return value - std::floor(value);
}

inline float hash(float x, float y) {
    return fract(std::sin(x * 12.9898f + y * 78.233f) * 43758.5453f);
}

inline float noise(float x, float y) {
    const float cellX = std::floor(x);
    const float cellY = std::floor(y);
    const float localX = fract(x);
    const float localY = fract(y);
    const float blendX = localX * localX * (3.0f - 2.0f * localX);
    const float blendY = localY * localY * (3.0f - 2.0f * localY);
    const float a = hash(cellX, cellY);
    const float b = hash(cellX + 1.0f, cellY);
    const float c = hash(cellX, cellY + 1.0f);
    const float d = hash(cellX + 1.0f, cellY + 1.0f);
    const float top = a + (b - a) * blendX;
    const float bottom = c + (d - c) * blendX;
    return top + (bottom - top) * blendY;
}

inline unsigned char encode(float centeredNoise) {
    return static_cast<unsigned char>(std::lround(
        std::clamp(centeredNoise + 0.5f, 0.0f, 1.0f) * 255.0f));
}

inline bool Ensure(IRenderBackend& backend, RenderHandle& texture) {
    if (texture != 0) return true;

    std::vector<unsigned char> pixels(
        static_cast<std::size_t>(kTextureSize) * static_cast<std::size_t>(kTextureSize) * 4u);
    for (int y = 0; y < kTextureSize; ++y) {
        for (int x = 0; x < kTextureSize; ++x) {
            const float px = static_cast<float>(x);
            const float py = static_cast<float>(y);

            // Match UIColor.frag.wgsl at one sample per logical material pixel.
            const float materialX = px / 4.5f;
            const float materialY = py / 4.5f;
            const float microX = materialX * 0.83f + materialY * 0.56f;
            const float microY = materialY * 0.83f - materialX * 0.56f;
            const float micro = noise(microX * 4.65f + 53.7f, microY * 4.65f + 17.9f);
            const float microCross = noise(-microY * 3.85f + 91.1f, microX * 3.85f + 6.4f);
            const float fine = noise(materialX * 1.65f + 7.3f, materialY * 1.65f + 2.1f);
            const float body = noise(materialX * 0.58f + 19.0f, materialY * 0.58f + 47.0f);
            const float uiNoise = std::clamp((micro - 0.5f) * 0.30f
                                                  + (microCross - 0.5f) * 0.16f
                                                  + (fine - 0.5f) * 0.39f
                                                  + (body - 0.5f) * 0.27f,
                                              -0.5f, 0.5f);

            // Match the full-screen plain backdrop's slightly coarser grain.
            const float rotatedX = px * 0.83f + py * 0.56f;
            const float rotatedY = py * 0.83f - px * 0.56f;
            const float backgroundMicro = noise(rotatedX / 1.05f + 53.7f,
                                                rotatedY / 1.05f + 17.9f);
            const float backgroundFine = noise(px / 2.7f + 7.3f, py / 2.7f + 2.1f);
            const float backgroundBody = noise(px / 7.8f + 19.0f, py / 7.8f + 47.0f);
            const float backgroundNoise = std::clamp((backgroundMicro - 0.5f) * 0.40f
                                                          + (backgroundFine - 0.5f) * 0.38f
                                                          + (backgroundBody - 0.5f) * 0.24f,
                                                      -0.5f, 0.5f);

            const std::size_t offset =
                (static_cast<std::size_t>(y) * static_cast<std::size_t>(kTextureSize)
                 + static_cast<std::size_t>(x)) * 4u;
            pixels[offset + 0] = encode(uiNoise);
            pixels[offset + 1] = encode(backgroundNoise);
            pixels[offset + 2] = 128u;
            pixels[offset + 3] = 255u;
        }
    }

    TextureUploadParams params;
    params.minFilter = TextureFilterMode::Nearest;
    params.magFilter = TextureFilterMode::Nearest;
    params.wrapS = TextureWrapMode::ClampToEdge;
    params.wrapT = TextureWrapMode::ClampToEdge;
    return backend.uploadRgbaTexture2D(texture, kTextureSize, kTextureSize, pixels, params);
}

} // namespace DawGrainTexture
