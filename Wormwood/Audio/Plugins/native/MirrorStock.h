#pragma once
#include <array>
#include <atomic>
#include <cstdint>
#include <string>
#include "json.hpp"
#include "Host/Vst3Host.h"
extern "C" bool ww_stock_editor_parent(void*, uintptr_t);
// Share the native view handle and lifetime with the other formats, but give
// an in-process stock editor the workstation's keyboard ownership policy.
extern "C" bool ww_stock_performance_keyboard();
Vst3UiWindow* MirrorStock_CreateWindow(const char*, int, int, bool (*)());

extern "C" void* ww_stock_new(const char*,uint32_t);
extern "C" void ww_stock_free(void*);
extern "C" char* ww_stock_control(void*,const char*);
extern "C" void ww_stock_release(char*);
extern "C" size_t ww_stock_latency(void*);
extern "C" bool ww_stock_set(void*,uint32_t,double,bool);
extern "C" bool ww_stock_reset(void*);
extern "C" bool ww_stock_reset_automation(void*);
extern "C" bool ww_stock_render(void*,float (*)[2],size_t,const float*);

struct MirrorStock {
    void* device;
    std::string title;
    Vst3UiWindow* window = nullptr;
    nlohmann::json editorSize;
    std::atomic<bool> bypassed{false};
    nlohmann::json params;
    MirrorStock(const std::string& id,uint32_t rate,const std::string& name):device(ww_stock_new(id.c_str(),rate)),title(name) {
        if(!device)throw std::runtime_error("Cannot load installed Mirror stock processor: "+id);
        try {editorSize=control({{"op","editor_size"}});refresh();} catch(...){ww_stock_free(device);throw;}
    }
    bool hasEditor() const {return editorSize.is_array();}
    void closeEditor(){
        if(!window)return;
        ww_stock_editor_parent(device,0);
        Vst3UI_CloseWindow(window);
        window=nullptr;
    }
    ~MirrorStock(){closeEditor();ww_stock_free(device);}
    void openEditor(){
        if(!hasEditor())return;
        if(!window){
            window=MirrorStock_CreateWindow(title.c_str(), editorSize.at(0).get<int>(),
                editorSize.at(1).get<int>(), ww_stock_performance_keyboard);
            if(!window)throw std::runtime_error("Could not create the stock editor window");
            auto* parent=Vst3UI_GetContentView(window);
            if(!parent || !ww_stock_editor_parent(device,reinterpret_cast<uintptr_t>(parent))){
                closeEditor();
                throw std::runtime_error("Could not attach the stock editor");
            }
        }
        Vst3UI_ShowWindow(window);
    }
    nlohmann::json control(const nlohmann::json& request){
        char* output=ww_stock_control(device,request.dump().c_str());
        std::unique_ptr<char,decltype(&ww_stock_release)> reply(output,&ww_stock_release);
        auto result=nlohmann::json::parse(reply.get());
        if(result.contains("error"))throw std::runtime_error(result.at("error").get<std::string>());
        return result;
    }
    void refresh(){if(!hasEditor())params=control({{"op","parameters"}});}
    bool process(const float* il,const float* ir,float* ol,float* or_,size_t frames,const float* held){
        float pcm[2048][2]; if(frames>2048)return false;
        for(size_t i=0;i<frames;i++){pcm[i][0]=il[i];pcm[i][1]=ir[i];}
        if(!ww_stock_render(device,pcm,frames,held))return false;
        for(size_t i=0;i<frames;i++){ol[i]=pcm[i][0];or_[i]=pcm[i][1];}
        return true;
    }
};
