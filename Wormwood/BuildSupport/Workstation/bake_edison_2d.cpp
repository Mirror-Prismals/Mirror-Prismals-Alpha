// Optional offline art import. Supply the artist's UiOutlet.h and its palette
// on the include path alongside GLM and libpng. Run from Wormwood. Neither
// the game nor the app build needs the original drawing or this exporter.
#include <fstream>
#include <vector>
#include <png.h>
#include "UiOutlet.h"

using glm::vec2;
using glm::vec3;
using glm::vec4;
using Pixel = glm::u8vec4;

// Cardinal emits ordered colored triangles. Supersample them in their original
// coordinate system, keeping the 112-unit face and 11-unit extrusion anchored
// in the first 128 units for BOTH variants. Only the cable extends the canvas.
static std::vector<Pixel> bake(bool connected, int width, int height) {
    constexpr int aa = 3;
    const int w = width * aa, h = height * aa;
    std::vector<vec4> samples(w * h, vec4(0));
    auto paint = [&](vec2 a, vec2 b, vec2 c, vec3 ca, vec3 cb, vec3 cc) {
        auto cross = [](vec2 p, vec2 q) {return p.x*q.y-p.y*q.x;};
        const float area = cross(b-a,c-a);
        if (std::abs(area) < 1e-7f) return;
        vec2 low = glm::max(vec2(0),glm::floor(glm::min(a,glm::min(b,c))));
        vec2 high = glm::min(vec2(w,h),glm::ceil(glm::max(a,glm::max(b,c))));
        for (int y=int(low.y); y<high.y; ++y) for (int x=int(low.x); x<high.x; ++x) {
            vec2 p(x+0.5f,y+0.5f);
            float u=cross(b-p,c-p)/area, v=cross(c-p,a-p)/area, t=cross(a-p,b-p)/area;
            if (std::min({u,v,t}) < -1e-5f) continue;
            // The drawing multiplies its backdrop by 0.74 under the cord.
            // Use a transparent shadow so it works on every panel color.
            samples[y*w+x] = ca.r<0 ? vec4(0,0,0,0.26f) : vec4(u*ca+v*cb+t*cc,1);
        }
    };
    constexpr float scale = 2 * aa;
    UiOutlet::Draw(14*scale,14*scale,scale,connected,false,vec3(-1),paint);
    std::vector<Pixel> pixels;
    for (int y=0; y<h; y+=aa) for (int x=0; x<w; x+=aa) {
        vec4 sum(0);
        for (int j=0; j<aa; ++j) for (int i=0; i<aa; ++i) sum+=samples[(y+j)*w+x+i];
        if (sum.a>0) sum=vec4(vec3(sum)/sum.a,sum.a/(aa*aa));
        pixels.emplace_back(glm::round(glm::clamp(sum,0.f,1.f)*255.f));
    }
    return pixels;
}
int main() {
    static_assert(sizeof(Pixel)==4);
    auto socket=bake(false,256,256), plug=bake(true,448,768);
    std::ofstream file("Art/AudioWorkstation/Baked/Edison2D.rgba8",std::ios::binary);
    for (auto image : {&socket,&plug})
        file.write(reinterpret_cast<const char*>(image->data()),image->size()*4);
    file.close();
    // Square drag ghost includes the rubber boot and start of the cord.
    png_image png{};
    png.version=PNG_IMAGE_VERSION; png.width=png.height=320; png.format=PNG_FORMAT_RGBA;
    return file && png_image_write_to_file(&png,"Art/AudioWorkstation/Baked/Drag/Edison2D.png",
                                          0,plug.data(),448*4,nullptr) ? 0 : 1;
}
