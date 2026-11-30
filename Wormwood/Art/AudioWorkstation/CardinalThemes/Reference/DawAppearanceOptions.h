#pragma once
#include <array>
#include "UiHardwareColors.h"
#include <string>
#include <cstdio>
#include <glm/glm.hpp>

namespace DawAppearanceOptions {
inline int FieldCount(int page) {
    if(UiHardwareColors::IsPage(page))return UiHardwareColors::pages[page-UiHardwareColors::firstPage].count;
    if(page==16)return 1;
    if(page==12||page==15)return 2;
    return page==0||page==1||page==4||page==5||page==6||page==8||page==11||page==13||page==14?6:4;
}
inline const char* Key(int page,int field) {
    static constexpr const char* pin[]={"pinwheel_sky_top","pinwheel_sky_bottom","pinwheel_hill_back",
        "pinwheel_hill_middle","pinwheel_hill_front","pinwheel_symbol"};
    static constexpr const char* wave[]={"red_wave_color_a","red_wave_color_b"};
    static constexpr const char* glass[]={"glass_base","glass_tint"};
    if(field<1||field>FieldCount(page))return "";
    if(const auto* swatch=UiHardwareColors::Field(page,field))return swatch->key;
    if(page==11)return pin[field-1];
    if(page==12)return wave[field-1];
    if(page==15)return glass[field-1];
    if(page==16)return "splash_text_color";
    return "";
}
inline const char* Label(int page,int field) {
    static constexpr const char* pin[]={"SKY TOP","SKY HORIZON","BACK HILL","MIDDLE HILL","FRONT HILL","PINWHEEL"};
    static constexpr const char* wave[]={"WAVE COLOR A","WAVE COLOR B"};
    static constexpr const char* glass[]={"BASE COLOR","GLASS COLOR / OPACITY"};
    static constexpr const char* notes[]={"C NOTES","C# NOTES","D NOTES","D# NOTES","E NOTES","F NOTES",
        "F# NOTES","G NOTES","G# NOTES","A NOTES","A# NOTES","B NOTES"};
    if(field<1||field>FieldCount(page))return "";
    if(const auto* swatch=UiHardwareColors::Field(page,field))return swatch->label;
    if(page==11)return pin[field-1];
    if(page==12)return wave[field-1];
    if(page==15)return glass[field-1];
    if(page==16)return "SPLASH TEXT";
    if(page==13||page==14)return notes[(page-13)*6+field-1];
    return "";
}
inline glm::vec4 DefaultColor(const std::string& key) {
    for(const auto& swatch:UiHardwareColors::swatches)if(key==swatch.key)return glm::vec4(swatch.color,1);
    if(key=="splash_text_color")return {241.f/255,10.f/255,7.f/255,1};
    if(key=="glass_base")return {.92f,.025f,.08f,1};
    if(key=="glass_tint")return {1,.68f,.72f,.085f};
    // A hidden swatch stores the integer count in one byte, like visibility
    // swatches elsewhere. The UI presents it as a layer count, never a color.
    if(key=="glass_layers")return {22.f/255,0,0,1};
    if(key=="pinwheel_sky_top")return {120.f/255,190.f/255,250.f/255,1};
    if(key=="pinwheel_sky_bottom")return {10.f/255,80.f/255,200.f/255,1};
    if(key=="pinwheel_hill_back")return {.08f,.90f,.37f,1};
    if(key=="pinwheel_hill_middle")return {.16f,.72f,.36f,1};
    if(key=="pinwheel_hill_front")return {.24f,.52f,.28f,1};
    if(key=="pinwheel_symbol")return {60.f/255,110.f/255,1,1};
    if(key=="red_wave_color_a")return {.5f,0,0,1};
    if(key=="red_wave_color_b")return {.25f,0,0,1};
    return glm::vec4(1);
}
inline glm::vec4 Color(const DawContext& daw,const std::string& key) {
    const auto it=daw.activeThemeSurfaceColors.find(key);
    const auto original=DefaultColor(key);
    if(it==daw.activeThemeSurfaceColors.end())return original;
    // A reset hex swatch represents the exact authored default, rather than
    // introducing a small rounding change to the original float colors.
    const auto rounded=glm::round(original*255.f)/255.f;
    if(glm::all(glm::lessThan(glm::abs(it->second-rounded),glm::vec4(.00001f))))return original;
    return it->second;
}
inline std::string Hex(glm::vec4 color) {
    color=glm::round(glm::clamp(color,glm::vec4(0),glm::vec4(1))*255.f);
    char value[9];std::snprintf(value,sizeof(value),"%02X%02X%02X%02X",
        static_cast<unsigned>(color.r),static_cast<unsigned>(color.g),static_cast<unsigned>(color.b),static_cast<unsigned>(color.a));
    return value;
}
inline void InitDraft(DawContext& daw,const DawThemePreset& preset) {
    for(int page=11;page<=12;++page)for(int i=1;i<=FieldCount(page);++i) {
        const std::string key=Key(page,i);
        if(!daw.themeDraftSurfaceHex.count(key))daw.themeDraftSurfaceHex[key]=Hex(DefaultColor(key));
    }
    for(const auto& swatch:UiHardwareColors::swatches)
        if(!daw.themeDraftSurfaceHex.count(swatch.key))daw.themeDraftSurfaceHex[swatch.key]=Hex(glm::vec4(swatch.color,1));
    for(size_t i=0;i<12;++i)daw.themeDraftMidiPitchHex[i]=Hex(preset.midiPitchPalette[i]);
    for(const char* key:{"glass_base","glass_tint","glass_layers","splash_text_color"})
        if(!daw.themeDraftSurfaceHex.count(key))daw.themeDraftSurfaceHex[key]=Hex(DefaultColor(key));
}
}
