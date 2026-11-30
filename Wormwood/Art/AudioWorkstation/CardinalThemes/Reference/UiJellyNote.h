#pragma once

#include <algorithm>
#include <cmath>
#include <glm/glm.hpp>

// Geometry-only appearance primitive. The caller supplies a triangle sink, so
// the workshop and future production controls can use the same material.
namespace UiJellyNote {
template<class Triangle>
void Draw(float x, float y, float w, float h, glm::vec3 tint,
          glm::vec3 background, bool selected,
          bool hovered, bool pressed, Triangle&& triangle) {
    if (w <= 0.0f || h <= 0.0f) return;
    auto quad = [&](glm::vec2 a, glm::vec2 b, glm::vec2 c, glm::vec2 d,
                    glm::vec3 ca, glm::vec3 cb, glm::vec3 cc, glm::vec3 cd) {
        triangle(a, b, c, ca, cb, cc);
        triangle(a, c, d, ca, cc, cd);
    };
    // Rounded silhouettes and smoothly interpolated surface lighting, with
    // fixed tessellation bounds even for very long notes.
    // Art-directed candy shell: compact rounded shoulders, a curved upper
    // reflection, saturated core, and a fine refracted light at the lower lip.
    // End lighting is measured in pixels so long notes keep the same material.
    const float radius = std::min(w * 0.46f, h * 0.28f);
    auto insetAt = [](float yy, float height, float r) {
        const float d = std::max(0.0f, r - std::min(yy, height - yy));
        return r - std::sqrt(std::max(0.0f, r * r - d * d));
    };
    auto silhouette = [&](float pad, float dy, glm::vec3 color) {
        const float hh = h + 2.0f * pad, ww = w + 2.0f * pad;
        for (int i = 0; i < 32; ++i) {
            float ya = hh * i / 32.0f, yb = hh * (i + 1) / 32.0f;
            float ia = insetAt(ya, hh, radius + pad), ib = insetAt(yb, hh, radius + pad);
            quad({x-pad+ia,y-pad+ya+dy}, {x-pad+ww-ia,y-pad+ya+dy},
                 {x-pad+ww-ib,y-pad+yb+dy}, {x-pad+ib,y-pad+yb+dy},
                 color,color,color,color);
        }
    };
    for (int layer = 5; layer >= 1; --layer) {
        const float amount = (6.0f - layer) * 0.042f;
        silhouette(layer * 0.65f, pressed ? 1.0f : 2.5f,
                   background * (1.0f - amount));
    }
    if (selected || hovered) silhouette(selected ? 1.8f : 1.0f, 0.0f,
        glm::mix(tint, glm::vec3(1.0f), selected ? 0.8f : 0.45f));
    silhouette(0.45f,0.0f,tint*0.42f);
    const int columns = std::clamp(static_cast<int>(w / 2.0f), 12, 192);
    constexpr int rows = 48;
    const float luminance=glm::dot(tint,glm::vec3(0.2126f,0.7152f,0.0722f));
    const glm::vec3 pigment=glm::clamp(glm::mix(glm::vec3(luminance),tint,1.28f),
                                     glm::vec3(0.025f),glm::vec3(0.95f));
    auto surface = [&](float u, float v) {
        const float inset=insetAt(v*h,h,radius);
        const float px=inset+(w-2*inset)*u;
        const float side=std::min(px,w-px);
        const float end=1.0f-glm::smoothstep(0.0f,radius*1.8f,side);
        const float edgeDistance=std::min(side,std::min(v*h,(1-v)*h));
        const float edge=std::exp(-edgeDistance/1.2f);
        glm::vec3 color=pigment*(0.76f+0.23f*std::sin(v*3.14159265f)-0.19f*end-0.23f*edge);
        // The clear upper coating catches a broad, gently arched reflection.
        const float seam=0.43f-0.13f*end;
        const float reflection=glm::smoothstep(0.035f,0.10f,v)
            *(1.0f-glm::smoothstep(seam-0.025f,seam+0.025f,v));
        color=glm::mix(color,glm::vec3(0.97f,0.985f,1.0f),
            reflection*(0.61f-0.30f*v)*(1.0f-0.38f*end)*(pressed?0.72f:1.0f));
        const float glint=std::exp(-std::pow((v-0.13f)/0.048f,2.0f))
            *std::exp(-std::pow((px-radius*1.8f)/std::max(8.0f,std::min(w*0.30f,55.0f)),2.0f));
        color=glm::mix(color,glm::vec3(1.0f),glint*0.66f);
        const float lowerGlow=std::exp(-std::pow((v-0.83f)/0.12f,2.0f));
        color+=pigment*lowerGlow*0.31f*(1-0.65f*end);
        const float lip=std::exp(-std::pow((v-0.945f)/0.022f,2.0f));
        color=glm::mix(color,glm::mix(pigment,glm::vec3(1.0f),0.63f),lip*0.7f*(1-end));
        if (hovered) color+=glm::vec3(0.018f);
        return glm::clamp(color, glm::vec3(0.0f), glm::vec3(1.0f));
    };
    for (int iy = 0; iy < rows; ++iy) {
        float v0 = static_cast<float>(iy) / rows, v1 = static_cast<float>(iy+1) / rows;
        float i0 = insetAt(v0*h,h,radius), i1 = insetAt(v1*h,h,radius);
        for (int ix = 0; ix < columns; ++ix) {
            float u0 = static_cast<float>(ix)/columns, u1 = static_cast<float>(ix+1)/columns;
            quad({x+i0+(w-2*i0)*u0,y+h*v0}, {x+i0+(w-2*i0)*u1,y+h*v0},
                 {x+i1+(w-2*i1)*u1,y+h*v1}, {x+i1+(w-2*i1)*u0,y+h*v1},
                 surface(u0,v0),surface(u1,v0),surface(u1,v1),surface(u0,v1));
        }
    }
}
} // namespace UiJellyNote
