#pragma once
#include <array>
#include <atomic>
#include <cstdint>
#include <string>
#include "json.hpp"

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
    std::atomic<bool> bypassed{false};
    nlohmann::json params;
    MirrorStock(const std::string& id,uint32_t rate):device(ww_stock_new(id.c_str(),rate)) {
        if(!device)throw std::runtime_error("Cannot load installed Mirror stock processor: "+id);
        try {refresh();} catch(...){ww_stock_free(device);throw;}
    }
    ~MirrorStock(){ww_stock_free(device);}
    nlohmann::json control(const nlohmann::json& request){
        char* output=ww_stock_control(device,request.dump().c_str());
        std::unique_ptr<char,decltype(&ww_stock_release)> reply(output,&ww_stock_release);
        auto result=nlohmann::json::parse(reply.get());
        if(result.contains("error"))throw std::runtime_error(result.at("error").get<std::string>());
        return result;
    }
    void refresh(){params=control({{"op","parameters"}});}
    bool process(const float* il,const float* ir,float* ol,float* or_,size_t frames,const float* held){
        float pcm[2048][2]; if(frames>2048)return false;
        for(size_t i=0;i<frames;i++){pcm[i][0]=il[i];pcm[i][1]=ir[i];}
        if(!ww_stock_render(device,pcm,frames,held))return false;
        for(size_t i=0;i<frames;i++){ol[i]=pcm[i][0];or_[i]=pcm[i][1];}
        return true;
    }
};
