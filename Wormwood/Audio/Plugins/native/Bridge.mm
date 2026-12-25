#include <cctype>
// Desktop-only Cardinal plugin backends adapted to Wormwood track identities.
// All entry points run on the workstation's control/render-ahead thread. The
// native audio callback only consumes its existing prepared PCM queue.
#import <Cocoa/Cocoa.h>
#include "Bridge.h"
#include "MirrorStock.h"
#include "Host/Vst3Host.h"
#include "Host/Vst2Host.h"
#include "json.hpp"
#include "InsertAssignment.h"
#include "StockEq.h"
#include "StockTuner.h"
#include "StockVuMeter.h"
#include "StockBalancePan.h"
#include "StockSidechain.h"
#include "AutomationParameters.h"
#include "BrowserPreview.h"
#include <map>
#include <limits>
#include <stdexcept>
#include <chrono>
using Json=nlohmann::json;
namespace {
using StockControls=StockEqAutomation::Controls;
struct InlineParameter {uint32_t id;std::string name;int32_t steps;double authored=0.;bool pending=false;double defaultValue=0.;};
struct Insert {
    uint64_t id=0;std::string track;std::string chain="playback";Vst3AvailablePlugin descriptor;
    Vst3Plugin* vst=nullptr;ClapPlugin* clap=nullptr;AudioUnitPlugin* au=nullptr;
    bool bendActive=false;
    int lastWheel=0;
    uint32_t latencyFrames=0;
    bool latencyValid=true;
    size_t dryPosition=0;
    std::vector<std::array<float,2>> dryDelay;
    uint32_t reportedLatency() const { return mirror?ww_stock_latency(mirror->device):stock?(stock->linearPhase.load()?StockEqDsp::LinearPath::latency:0):(vu||tuner||balancePan||sidechain)?0:vst?vst->latencyFrames:clap?clap->latencyFrames:au->latencyFrames; }
    void prepareLatency() {
        const auto next=reportedLatency();
        latencyValid=false;
        if(next>1048576)throw std::runtime_error("Plugin latency exceeds supported limit");
        if(next!=latencyFrames){dryDelay.assign(next,{0.f,0.f});dryPosition=0;latencyFrames=next;}
        latencyValid=true;
    }
    std::array<float,128> held{};
    std::unique_ptr<LShapingTrackState> stock;
    std::unique_ptr<StockTuner> tuner;
    std::unique_ptr<StockVuMeter> vu;
    std::unique_ptr<MirrorStock> mirror;
    std::unique_ptr<StockBalancePan> balancePan;
    std::unique_ptr<StockSidechain> sidechain;

    StockControls stockControls;
    std::string inlineKind;std::vector<InlineParameter> inlineParameters;
    std::vector<InlineParameter> exposed;
    std::vector<uint32_t> picks;
    bool configuring=false,custom=false;
    double readControl(uint32_t key) const {
        return CardinalAutomation::finiteNormalized(vst?vst->controller->getParamNormalized(key):
            clap?ClapSystemLogic::GetNormalizedParam(*clap,key):AudioUnitSystemLogic::GetNormalizedParam(*au,key));
    }
    void initControls(){
        if(!inlineKind.empty() || (vst && (!vst->controller || vst->controller->getParameterCount()>4096)))return;
        if(vst){
            for(int i=0;i<vst->controller->getParameterCount();++i){
                Steinberg::Vst::ParameterInfo info{};
                if(vst->controller->getParameterInfo(i,info)!=Steinberg::kResultOk ||
                    info.flags&(Steinberg::Vst::ParameterInfo::kIsHidden|Steinberg::Vst::ParameterInfo::kIsReadOnly))continue;
                exposed.push_back({info.id,CardinalAutomation::title(info.title,128),info.stepCount});
            }
        }else{
            for(const auto& v:CardinalAutomation::parameters(*this))
                if(v.at("writable").get<bool>())exposed.push_back({v.at("id").get<uint32_t>(),v.at("label").get<std::string>(),0});
        }
    }
    void panel(Json& row){
        if(exposed.empty())return;
        if(configuring){
            auto touch=vst?vst->editorTouch.exchange(0):0;
            for(auto& c:exposed){
                bool changed=touch==uint64_t(c.id)+1;
                if(!vst){
                    double current=readControl(c.id);
                    changed=std::abs(current-c.authored)>1.e-6;
                    c.authored=current;
                }
                if(!changed)continue;
                custom=true;
                if(std::find(picks.begin(),picks.end(),c.id)==picks.end())picks.push_back(c.id);
            }
        }
        row["inline"]="external";row["configuring"]=configuring;row["custom_controls"]=custom;
        auto& controls=row["inline_parameters"]=Json::array();
        auto append=[&](const InlineParameter& c){
            controls.push_back({{"id",c.id},{"name",c.name.empty()?"Parameter "+std::to_string(c.id):c.name},
                {"steps",c.steps},{"value",readControl(c.id)}});
        };
        if(custom){
            for(auto key:picks)for(auto& c:exposed)if(c.id==key){append(c);break;}
        }else for(size_t i=0;i<std::min<size_t>(6,exposed.size());++i)append(exposed[i]);
    }
    bool instrument()const{return descriptor.isInstrument;}
    Vst3UiWindow* window()const{return mirror?mirror->window:(stock||vu||tuner||balancePan||sidechain)?nullptr:vst?vst->uiWindow:clap?clap->uiWindow:au->uiWindow;}
    std::atomic<bool>& bypass(){return vu?vu->bypassed:mirror?mirror->bypassed:sidechain?sidechain->bypassed:balancePan?balancePan->bypassed:tuner?tuner->bypassAtomic:stock?stock->bypassed:vst?vst->bypassed:clap?clap->bypassed:au->bypassed;}
};
struct Host {
    const std::thread::id controlThread=std::this_thread::get_id();
    Vst3Context ctx;std::vector<Insert> inserts;uint64_t next=1;std::string reply;
    Vst3Context* borrowedClapLibraries=nullptr;
    std::unique_ptr<Host> browserPreview;
    size_t browserPreviewIndex=std::numeric_limits<size_t>::max();
    std::chrono::steady_clock::time_point browserPreviewStarted;
    std::map<std::string,int64_t> nextFrame,continuousFrames;
    std::array<float,2048> a{},b{},c{},d{};
    bool scanned=false;
    std::map<std::string,std::string> inlineKinds;
    ~Host(){browserPreview.reset();for(auto& p:inserts)destroy(p);ClapSystemLogic::Cleanup(ctx);AudioUnitSystemLogic::CleanupBackend(ctx);}
    void destroy(Insert& p){if(p.vu){p.vu.reset();return;}if(p.mirror){p.mirror.reset();return;}if(p.sidechain){p.sidechain.reset();return;}if(p.balancePan){p.balancePan.reset();return;}if(p.tuner){p.tuner.reset();return;}if(p.stock){p.stock.reset();return;}if(p.vst)Vst3SystemLogic::Destroy(ctx,p.vst);else if(p.clap)ClapSystemLogic::DestroyPlugin(ctx,p.clap);else AudioUnitSystemLogic::DestroyPlugin(ctx,p.au);}
    Insert& find(uint64_t id){for(auto& p:inserts)if(p.id==id)return p;throw std::runtime_error("Plugin insert no longer exists");}
    static const char* format(HostedPluginFormat f){switch(f){case HostedPluginFormat::Vst3:return "VST3";case HostedPluginFormat::Clap:return "CLAP";case HostedPluginFormat::AudioUnit:return "Audio Unit";case HostedPluginFormat::Vst2:return "VST2";}return "Unknown";}
    Json status(){Json rows=Json::array(),catalog=Json::array();
        for(auto& p:inserts){
            Json row={{"id",p.id},{"track",p.track},{"chain",p.chain},{"name",p.descriptor.name},{"plugin_id",p.descriptor.uniqueId},{"instrument",p.instrument()},
                {"format",(p.mirror||p.stock||p.vu||p.tuner||p.balancePan||p.sidechain)?"Stock":format(p.descriptor.format)},{"bypassed",p.bypass().load()},{"latency_frames",p.latencyFrames},
                {"editor_open",p.window()&&Vst3UI_IsWindowVisible(p.window())},{"stock",bool(p.mirror||p.stock||p.vu||p.tuner||p.balancePan||p.sidechain)}};
            p.panel(row);
            if(!p.inlineKind.empty()){
                row["inline"]=p.inlineKind;row["inline_parameters"]=Json::array();
                if(p.vst&&p.vst->controller)for(auto& info:p.inlineParameters){
                    const double current=p.vst->controller->getParamNormalized(info.id);
                    if(info.pending&&std::abs(current-info.authored)<1.e-6)info.pending=false;
                    const double value=info.pending?info.authored:current;
                    Steinberg::Vst::String128 text{};p.vst->controller->getParamStringByValue(info.id,value,text);
                    row["inline_parameters"].push_back({{"id",info.id},{"name",info.name},{"value",std::isfinite(value)?value:0.},{"text",CardinalAutomation::title(text,128)},{"steps",info.steps},{"default",info.defaultValue}});
                }
            }
            if(p.mirror && p.mirror->hasEditor())row["native_editor"]=true;
            else if(p.mirror){row["inline"]="mirror-stock";row["inline_parameters"]=p.mirror->params;
                if(p.descriptor.uniqueId=="hyacinth"||p.descriptor.uniqueId=="color-distortion"||p.descriptor.uniqueId=="color-distortion-midi")row["panel_meters"]=p.mirror->control({{"op","panel_meters"}});
                if(p.descriptor.uniqueId=="starried")row["starried_meters"]=p.mirror->control({{"op","starried_meters"}});
                if(p.descriptor.uniqueId=="real-summer")row["summer_meters"]=p.mirror->control({{"op","summer_meters"}});
            }
            if(p.sidechain){row["state"]=p.sidechain->state();row["reduction_db"]=p.sidechain->reduction;}
            if(p.vu){row["state"]=p.vu->state();row["level_dbfs"]=p.vu->dbfs();p.vu->addReadings(row);}
            if(p.balancePan)row["state"]=p.balancePan->state();
            if(p.tuner){row["state"]=p.tuner->state();row["frequency_hz"]=p.tuner->frequency;row["confidence"]=p.tuner->confidence;}
            if(p.stock){
                row["state"]=LShapingSystemLogic::Serialize(*p.stock);
                row["dsp_health"]={{"invalid_coefficient_sets",p.stock->realtime.invalidCoefficientSets},
                    {"invalid_samples",p.stock->realtime.invalidSamples}};
                std::array<float,97> hz{},db{};
                for(size_t i=0;i<hz.size();++i)hz[i]=20*std::pow(1000.f,float(i)/96.f);
                LShapingSystemLogic::ResponseCurveDb(*p.stock,hz.data(),db.data(),97,ctx.sampleRate);
                if(p.stock->bypassed.load(std::memory_order_relaxed))db.fill(0.f);
                row["response_db"]=db;
            }
            // Observe edits made inside a native editor on its control thread.
            // This bounded metadata is never queried by the audio callback.
            if(!p.mirror && !p.vu && !p.stock && !p.tuner && !p.balancePan && !p.sidechain && row["editor_open"].get<bool>()){
                Json values=Json::array();
                const auto add=[&](uint32_t id,double value){
                    if(values.size()<4096 && std::isfinite(value))values.push_back({id,value});
                };
                if(p.vst && p.vst->controller){
                    for(auto id:p.vst->writableParameters)add(id,p.vst->controller->getParamNormalized(id));
                }else if(p.clap){
                    for(const auto& info:p.clap->parameterInfo)add(info.id,ClapSystemLogic::GetNormalizedParam(*p.clap,info.id));
                }else if(p.au){
                    for(const auto& info:p.au->parameterInfo)add(info.id,AudioUnitSystemLogic::GetNormalizedParam(*p.au,info.id));
                }
                row["editor_parameters"]=std::move(values);
            }
            rows.push_back(std::move(row));
        }
        catalog.push_back({{"stock","LShaping"},{"name","U Shaping EQ"},{"format","Stock"},{"instrument",false}});
        catalog.push_back({{"stock","BalancePan"},{"name","Balance / Pan"},{"format","Stock"},{"instrument",false}});
        catalog.push_back({{"stock","Sidechain"},{"name","Sidechain"},{"format","Stock"},{"instrument",false}});
        catalog.push_back({{"stock","VuMeter"},{"name","VU Meter"},{"format","Stock"},{"instrument",false}});
        catalog.push_back({{"stock","Tuner"},{"name","Tuner"},{"format","Stock"},{"instrument",false}});
        for(size_t i=0;i<ctx.availablePlugins.size();++i){
            auto& p=ctx.availablePlugins[i];
            std::string folder;
            const auto marker=p.modulePath.find("/USER_PLUGINS/");
            if(marker!=std::string::npos){
                std::filesystem::path parent;
                for(const auto& part:std::filesystem::path(p.modulePath.substr(marker+14))){
                    auto ext=part.extension().string();
                    std::transform(ext.begin(),ext.end(),ext.begin(),[](unsigned char c){return std::tolower(c);});
                    if(ext==".vst3"||ext==".vst"||ext==".clap"||ext==".component")break;
                    parent/=part;
                }
                folder=parent.string();
            }
            catalog.push_back({{"index",i},{"plugin_id",p.uniqueId},{"name",p.name},{"format",format(p.format)},{"instrument",p.isInstrument},{"vendor",p.vendor},{"folder",folder}});
            if(auto found=inlineKinds.find(p.uniqueId);found!=inlineKinds.end())catalog.back()["inline"]=found->second;
        }
        return {{"available",true},{"scanned",scanned},{"inserts",rows},{"catalog",catalog},{"sample_rate",ctx.sampleRate}};
    }
    void open(Insert& p){if(p.mirror){p.mirror->openEditor();return;}if(p.stock||p.vu||p.tuner||p.balancePan||p.sidechain||!p.inlineKind.empty())return;if(p.vst)Vst3SystemLogic::Vst3_OpenPluginUI(*p.vst);else if(p.clap)ClapSystemLogic::OpenPluginUI(*p.clap);else AudioUnitSystemLogic::OpenPluginUI(*p.au);}
    void hide(Insert& p){
        if(!p.window())return;
        if(p.clap&&p.clap->guiCreated&&p.clap->gui)p.clap->gui->hide(p.clap->plugin);
        Vst3UI_HideWindow(p.window());
        if(p.vst)p.vst->uiVisible=false;else if(p.clap)p.clap->uiVisible=false;else if(p.au)p.au->uiVisible=false;
    }
    void reset(Insert& p){
        std::fill(p.dryDelay.begin(),p.dryDelay.end(),std::array<float,2>{0.f,0.f});p.dryPosition=0;
        // Called between render ranges on seeks/reconfiguration, never concurrently with process.
        p.held.fill(0);
        if(p.vst)p.vst->tuningVoices.clear();if(p.clap)p.clap->tuningVoices.clear();if(p.au)p.au->tuningVoices.clear();
        if(p.mirror){if(!ww_stock_reset(p.mirror->device))throw std::runtime_error("Stock effect reset failed");}
        else if(p.sidechain){p.sidechain->reset();}
        else if(p.balancePan){p.balancePan->reset();}
        else if(p.vu){p.vu->reset();}
        else if(p.tuner){p.tuner->reset();}
        else if(p.stock){LShapingSystemLogic::ResetPath(*p.stock,LShapingSystemLogic::ProcessingPath::Realtime);}
        else if(p.vst){p.vst->processor->setProcessing(false);p.vst->processor->setProcessing(true);p.vst->realtimeResetRequested.store(false);}
        else if(p.clap&&p.clap->plugin&&p.clap->active){
            // A transport reset precedes process(), including the first block
            // after transferring preparation to its independent thread.
            p.clap->audioThreadHash.store(static_cast<uint64_t>(std::hash<std::thread::id>{}(std::this_thread::get_id())),std::memory_order_relaxed);
            p.clap->plugin->reset(p.clap->plugin);
        }
        else if(p.au){ /* AU reset uses the backend adapter below. */ AudioUnitSystemLogic::Reset(*p.au); }
    }
    void rate(double rate){if(rate==ctx.sampleRate)return;
        if(rate<8000||rate>384000)throw std::runtime_error("Invalid plugin sample rate");
        for(auto& p:inserts)if(p.clap&&p.clap->vst2)
            throw std::runtime_error("Reload the VST2 insert after changing the device sample rate");
        // Preserve native state and identities while re-activating at the device/export rate.
        ctx.sampleRate=rate;
        for(auto& p:inserts){
            if(p.mirror){bool reopen=p.window()&&Vst3UI_IsWindowVisible(p.window());p.mirror->closeEditor();p.mirror->control({{"op","rate"},{"rate",uint32_t(rate)}});p.mirror->refresh();if(reopen)p.mirror->openEditor();}
            else if(p.stock||p.vu||p.tuner||p.balancePan||p.sidechain){}
            else if(p.vst){if(!Vst3SystemLogic::Reconfigure(ctx,*p.vst))throw std::runtime_error("VST3 rejected sample rate");}
            else if(p.clap){p.clap->restartRequested.store(true);}
            else AudioUnitSystemLogic::Reconfigure(ctx,*p.au);
            reset(p);
        }
        ClapSystemLogic::UpdateMainThread(ctx);nextFrame.clear();continuousFrames.clear();
    }
};
}
extern "C" void* ww_plugins_create(){try{return new Host;}catch(...){return nullptr;}}
extern "C" bool ww_plugins_stage_sidechain(void* opaque,uint64_t id,const float* pcm,int frames){
    if(!opaque||!pcm||frames<0||frames>1048576)return false;
    try{auto& p=static_cast<Host*>(opaque)->find(id);if(!p.sidechain)return false;for(int i=0;i<frames;++i)if(!std::isfinite(pcm[i])||pcm[i]<0)return false;p.sidechain->stage(pcm,frames);return true;}catch(...){return false;}
}
extern "C" void ww_plugins_destroy(void* p){delete static_cast<Host*>(p);}
extern "C" const char* ww_plugins_command(void* opaque,const char* request){
    auto& h=*static_cast<Host*>(opaque);
    if(std::this_thread::get_id()!=h.controlThread)return "{\"error\":\"Plugin controls require their owning control thread\"}";
    try{
        Json q=Json::parse(request);const auto op=q.at("op").get<std::string>();
        // Pure stock processing tests may own a host on a non-AppKit thread.
        // Native discovery, third-party factories and editor/controller paths
        // require macOS main in addition to the serialized control owner.
        if(![NSThread isMainThread]&&(op=="scan"||(op=="add"&&q.value("stock","")!="LShaping"&&q.value("stock","")!="Tuner"&&q.value("stock","")!="VuMeter"&&q.value("stock","")!="BalancePan"&&q.value("stock","")!="Sidechain")
            ||op=="editor"||op=="toggle_editor"||op=="browser_preview"||op=="browser_preview_cancel"))throw std::runtime_error("Native plugin discovery and UI require the main thread");
        if(op=="browser_preview_cancel"){
            h.browserPreview.reset();h.reply="{}";return h.reply.c_str();
        }else if(op=="browser_preview"){
            const auto index=q.at("index").get<size_t>();
            if(index>=h.ctx.availablePlugins.size())throw std::runtime_error("Invalid catalog preview selection");
            // A separate host owns the disposable editor and its DSP. Nothing
            // is inserted into, serialized from, or processed by the song.
            struct QuietEditor {
                bool previous=Vst3UI_SetPreviewMode(true);
                ~QuietEditor(){Vst3UI_SetPreviewMode(previous);}
            } quiet;
            if(!h.browserPreview || h.browserPreviewIndex!=index){
                h.browserPreview.reset();
                auto preview=std::make_unique<Host>();
                preview->ctx.sampleRate=h.ctx.sampleRate;
                preview->borrowedClapLibraries=&h.ctx;
                preview->ctx.availablePlugins.push_back(h.ctx.availablePlugins[index]);
                const auto add=Json{{"op","add"},{"index",0},{"track","browser-preview"},{"track_kind",preview->ctx.availablePlugins[0].isInstrument?"midi":"audio"}}.dump();
                const auto created=Json::parse(ww_plugins_command(preview.get(),add.c_str()));
                if(created.contains("error"))throw std::runtime_error(created["error"].get<std::string>());
                preview->open(preview->inserts.front());
                h.browserPreview=std::move(preview);h.browserPreviewIndex=index;
                h.browserPreviewStarted=std::chrono::steady_clock::now();
                h.reply="{\"pending\":true}";return h.reply.c_str();
            }
            if(std::chrono::steady_clock::now()-h.browserPreviewStarted<std::chrono::milliseconds(100)){
                h.reply="{\"pending\":true}";return h.reply.c_str();
            }
            ClapSystemLogic::UpdateMainThread(h.browserPreview->ctx);
            const auto image=Vst3UI_CapturePreview(h.browserPreview->inserts.front().window());
            h.browserPreview.reset();
            if(image.empty())throw std::runtime_error("This plugin does not provide a capturable editor");
            h.reply=Json{{"preview_image",image}}.dump();return h.reply.c_str();
        }else if(op=="scan"){
            if(!h.scanned || q.value("refresh",false)){const auto root=q.at("root").get<std::string>();
                h.browserPreview.reset();
                const auto userRoot=q.value("user_root",root+"/USER");
                struct ScanTransaction {
                    Host& host;std::vector<Vst3AvailablePlugin> previous;std::map<std::string,std::string> inlinePrevious;bool scanned;bool committed=false;
                    explicit ScanTransaction(Host& h):host(h),previous(h.ctx.availablePlugins),inlinePrevious(h.inlineKinds),scanned(h.scanned){}
                    ~ScanTransaction(){if(!committed){host.ctx.availablePlugins=std::move(previous);host.inlineKinds=std::move(inlinePrevious);host.scanned=scanned;}}
                } transaction(h);
                h.ctx.availablePlugins.clear();h.inlineKinds.clear();
                h.ctx.scanSystemVst=q.value("scan_system_vst",false);
                Vst3SystemLogic::Discover(h.ctx,userRoot,h.ctx.scanSystemVst);ClapSystemLogic::Initialize(h.ctx,root,userRoot);AudioUnitSystemLogic::InitializeBackend(h.ctx,userRoot);
                // These historical binaries share names with Mirror's five stock
                // packages. Imported copies must not make a disabled mod appear.
                static const std::array<const char*,6> legacyStockClasses={
                    "39EF548BA8624158B2F33682B4849D1D","78FBC0B1D5DF4C709658D789B4AF1601",
                    "4D69726148796163696E746830303031","56CAA81331B0479B9BB0C4D10B31DC49",
                    "4D697261436F6C6F7244697374303031","4D697261436F6C6F724D696469303031"};
                h.ctx.availablePlugins.erase(std::remove_if(h.ctx.availablePlugins.begin(),h.ctx.availablePlugins.end(),[&](const auto& entry){
                    return entry.format==HostedPluginFormat::Vst3&&std::find(legacyStockClasses.begin(),legacyStockClasses.end(),entry.uniqueId)!=legacyStockClasses.end();
                }),h.ctx.availablePlugins.end());
                if(q.contains("mod_plugins"))for(const auto& group:q.at("mod_plugins")){
                    const auto first=h.ctx.availablePlugins.size();
                    Vst3SystemLogic::Discover(h.ctx,group.at("root").get<std::string>());
                    std::vector<Vst3AvailablePlugin> replacements;
                    for(const auto& id:group.at("plugin_ids")){
                        const auto key=id.get<std::string>();bool found=false;
                        for(size_t i=first;i<h.ctx.availablePlugins.size();++i)if(h.ctx.availablePlugins[i].uniqueId==key){replacements.push_back(h.ctx.availablePlugins[i]);found=true;break;}
                        if(!found)throw std::runtime_error("Enabled mod VST3 class was not found: "+key);
                    }
                    // A selected package wins over an older USER installation of
                    // the same persistent class identity, with one catalog row.
                    for(const auto& replacement:replacements){
                        h.ctx.availablePlugins.erase(std::remove_if(h.ctx.availablePlugins.begin(),h.ctx.availablePlugins.end(),[&](const auto& old){return old.uniqueId==replacement.uniqueId;}),h.ctx.availablePlugins.end());
                        h.ctx.availablePlugins.push_back(replacement);
                        h.inlineKinds[replacement.uniqueId]=group.at("inline").get<std::string>();
                    }
                }
                std::sort(h.ctx.availablePlugins.begin(),h.ctx.availablePlugins.end(),[](auto& a,auto& b){return a.name<b.name;});h.scanned=true;transaction.committed=true;}
        }else if(op=="add"){
            h.rate(q.value("sample_rate",double(h.ctx.sampleRate)));
            const auto track=q.at("track").get<std::string>();
            const auto kind=q.value("track_kind","");
            const auto chain=q.value("chain","playback");
            if(chain!="playback"&&chain!="preamp")throw std::runtime_error("Unknown plugin chain");
            Vst3AvailablePlugin descriptor;
            const bool mirror=q.contains("mirror_device");
            const bool stock=q.value("stock","")=="LShaping";
            const bool vu=q.value("stock","")=="VuMeter";
            const bool tuner=q.value("stock","")=="Tuner";
            const bool balancePan=q.value("stock","")=="BalancePan";
            const bool sidechain=q.value("stock","")=="Sidechain";
            if(mirror){const auto& entry=q.at("mirror_device");descriptor.uniqueId=entry.at("stock");descriptor.name=entry.at("name");descriptor.isInstrument=entry.at("instrument");}
            else if(sidechain){if(chain!="playback"||kind=="mix")throw std::runtime_error("Sidechain requires a track or channel playback chain");descriptor.name="Sidechain";descriptor.uniqueId="Sidechain";}
            else if(balancePan){descriptor.name="Balance / Pan";descriptor.uniqueId="BalancePan";}
            else if(vu){descriptor.name="VU Meter";descriptor.uniqueId="VuMeter";}
            else if(tuner){descriptor.name="Tuner";descriptor.uniqueId="Tuner";}
            else if(stock){descriptor.name="U Shaping EQ";descriptor.uniqueId="LShaping";}
            else{auto index=q.at("index").get<size_t>();if(index>=h.ctx.availablePlugins.size())throw std::runtime_error("Invalid catalog selection");descriptor=h.ctx.availablePlugins[index];}
            if(kind!="audio"&&kind!="midi"&&kind!="mix"&&kind!="channel")throw std::runtime_error("Plugins require an audio/MIDI track, channel bus or mix bus");
            if(chain=="preamp"&&(kind!="audio"||descriptor.isInstrument))throw std::runtime_error("Audio capture preamps accept effects only");
            if(descriptor.isInstrument&&kind!="midi")throw std::runtime_error("Instruments require a MIDI track");
            PluginInserts::assign(h.inserts,track,descriptor.isInstrument,128,[&]{
                uint64_t id=q.value("restore_id",h.next);
                if(!id||id>=9007199254740991ULL||std::any_of(h.inserts.begin(),h.inserts.end(),[&](const auto& r){return r.id==id;}))
                    throw std::runtime_error("Invalid or duplicate project insert identity");
                h.next=std::max(h.next,id+1);
                Insert p;p.id=id;p.track=track;p.chain=chain;p.descriptor=descriptor;
                if(mirror){p.mirror=std::make_unique<MirrorStock>(descriptor.uniqueId,uint32_t(h.ctx.sampleRate),descriptor.name);return p;}
                if(sidechain){p.sidechain=std::make_unique<StockSidechain>();return p;}
                if(balancePan){p.balancePan=std::make_unique<StockBalancePan>();return p;}
                if(vu){p.vu=std::make_unique<StockVuMeter>();return p;}
                if(tuner){p.tuner=std::make_unique<StockTuner>();return p;}
                if(stock){p.stock=std::make_unique<LShapingTrackState>();return p;}
                switch(p.descriptor.format){
                    case HostedPluginFormat::Vst3:p.vst=Vst3SystemLogic::Create(h.ctx,p.descriptor);break;
                    case HostedPluginFormat::AudioUnit:p.au=AudioUnitSystemLogic::CreatePlugin(h.ctx,p.descriptor,p.instrument());break;
                    default:p.clap=ClapSystemLogic::CreatePlugin(h.ctx,p.descriptor,p.instrument(),h.borrowedClapLibraries);break;
                }
                if(!p.vst&&!p.clap&&!p.au)throw std::runtime_error("Plugin failed to initialize; check architecture and format support");
                if(p.vst){auto found=h.inlineKinds.find(p.descriptor.uniqueId);if(found!=h.inlineKinds.end()){
                    p.inlineKind=found->second;
                    const auto count=p.vst->controller->getParameterCount();
                    if(count>4096)throw std::runtime_error("Inline plugin parameter count exceeds limit");
                    for(Steinberg::int32 i=0;i<count;++i){Steinberg::Vst::ParameterInfo info{};
                        if(p.vst->controller->getParameterInfo(i,info)!=Steinberg::kResultOk)continue;
                        if(info.flags&(Steinberg::Vst::ParameterInfo::kIsHidden|Steinberg::Vst::ParameterInfo::kIsReadOnly))continue;
                        p.inlineParameters.push_back({info.id,CardinalAutomation::title(info.title,128),info.stepCount,p.vst->controller->getParamNormalized(info.id),false,info.defaultNormalizedValue});
                    }
                }}
                p.initControls();
                if(q.contains("panel_controls") && q.at("panel_controls").is_array()){
                    for(const auto& item:q.at("panel_controls")){
                        if(!item.is_number_unsigned())continue;
                        auto key=item.get<uint32_t>();
                        if(std::any_of(p.exposed.begin(),p.exposed.end(),[key](const auto& c){return c.id==key;})
                           && std::find(p.picks.begin(),p.picks.end(),key)==p.picks.end())p.picks.push_back(key);
                    }
                    p.custom=!p.picks.empty();
                }
                return p;
            },[&](Insert& retired){h.destroy(retired);});
            // Cardinal leaves a newly loaded editor closed. The Edison socket
            // is plugged only when the user opens its editor from that socket.
        }else if(op=="hide"){
            h.browserPreview.reset();
            if(q.contains("id"))h.hide(h.find(q.at("id")));
            else for(auto& p:h.inserts)h.hide(p);
        }else if(op=="toggle_editor"){
            auto& p=h.find(q.at("id"));
            if(p.window()&&Vst3UI_IsWindowVisible(p.window()))h.hide(p);else h.open(p);
        }else if(op=="editor"){
            auto& p=h.find(q.at("id"));
            if(q.contains("configure")){
                bool enable=q.at("configure").get<bool>();
                if(enable){
                    h.open(p);
                    if(p.vst)p.vst->editorTouch.store(0);
                    else for(auto& c:p.exposed)c.authored=p.readControl(c.id);
                }
                if(!enable && p.configuring){Json last;p.panel(last);}
                p.configuring=enable;
            }else if(q.contains("remove_control")){
                auto key=q.at("remove_control").get<uint32_t>();
                p.picks.erase(std::remove(p.picks.begin(),p.picks.end(),key),p.picks.end());
                if(p.picks.empty())p.custom=false;
            }else h.open(p);
        }
        else if(op=="bypass"){auto& p=h.find(q.at("id"));const bool bypassed=q.at("value").get<bool>();if(p.mirror)p.mirror->control({{"op","bypass"},{"value",bypassed}});p.bypass().store(bypassed);if(p.stock)p.stockControls.bypassed=bypassed;}
        else if(op=="remove"){
            auto id=q.at("id").get<uint64_t>();auto& p=h.find(id);h.destroy(p);
            h.inserts.erase(std::remove_if(h.inserts.begin(),h.inserts.end(),[&](auto& x){return x.id==id;}),h.inserts.end());
        }else if(op=="move"){
            auto& p=h.find(q.at("id"));if(p.instrument())throw std::runtime_error("The instrument stays before its effects");
            auto index=static_cast<size_t>(&p-h.inserts.data());int direction=q.at("direction").get<int>();
            for(int j=int(index)+(direction<0?-1:1);j>=0&&j<int(h.inserts.size());j+=(direction<0?-1:1))
                if(h.inserts[j].track==p.track&&h.inserts[j].chain==p.chain&&!h.inserts[j].instrument()){std::swap(h.inserts[index],h.inserts[j]);break;}
        }else if(op=="transfer"){
            auto& selected=h.find(q.at("id"));
            if(selected.instrument())throw std::runtime_error("Instruments cannot enter the audio preamp");
            const auto chain=q.at("chain").get<std::string>();
            if(selected.sidechain&&chain!="playback")throw std::runtime_error("External sidechain inserts stay in the playback chain");
            if(chain!="playback"&&chain!="preamp")throw std::runtime_error("Unknown plugin chain");
            if(q.value("track_kind","")!="audio")throw std::runtime_error("Only audio tracks have a preamp");
            // Move the owned instance, never serialize/recreate its DSP or UI.
            // Reserve and allocate before mutation so failure leaves it intact.
            std::vector<size_t> positions;positions.reserve(h.inserts.size());
            for(size_t i=0;i<h.inserts.size();++i)if(h.inserts[i].track==selected.track&&!h.inserts[i].instrument()&&(h.inserts[i].chain==chain||h.inserts[i].id==selected.id))positions.push_back(i);
            size_t from=0;for(size_t i=0;i<positions.size();++i)if(h.inserts[positions[i]].id==selected.id)from=i;
            const size_t to=std::min(q.at("index").get<size_t>(),positions.size()-1);
            selected.chain=chain;
            while(from<to){std::swap(h.inserts[positions[from]],h.inserts[positions[from+1]]);++from;}
            while(from>to){std::swap(h.inserts[positions[from]],h.inserts[positions[from-1]]);--from;}
        }else if(op=="reorder"){
            auto& p=h.find(q.at("id"));if(p.instrument())throw std::runtime_error("The instrument stays before its effects");
            // Reorder the selected track's effect positions without disturbing
            // other tracks, instrument ownership, editor windows or DSP state.
            std::vector<size_t> positions;size_t from=0;
            for(size_t i=0;i<h.inserts.size();++i)if(h.inserts[i].track==p.track&&h.inserts[i].chain==p.chain&&!h.inserts[i].instrument()){
                if(h.inserts[i].id==p.id)from=positions.size();positions.push_back(i);
            }
            const size_t to=std::min(q.at("index").get<size_t>(),positions.size()-1);
            while(from<to){std::swap(h.inserts[positions[from]],h.inserts[positions[from+1]]);++from;}
            while(from>to){std::swap(h.inserts[positions[from]],h.inserts[positions[from-1]]);--from;}
        }else if(op=="stock_parameter"){
            auto& p=h.find(q.at("id"));
            if(p.vu&&q.value("parameter","")=="reset_meter"){p.vu->requestReset();h.reply=h.status().dump();return h.reply.c_str();}
            if(p.sidechain){p.sidechain->parameter(q.at("parameter").get<std::string>(),q.at("value"));h.reply=h.status().dump();return h.reply.c_str();}
            if(p.balancePan){
                p.balancePan->parameter(q.at("parameter").get<std::string>(),q.at("value"));
                h.reply=h.status().dump();return h.reply.c_str();
            }
            if(p.tuner){
                const auto key=q.at("parameter").get<std::string>();const double value=q.at("value").get<double>();
                if(!std::isfinite(value))throw std::runtime_error("Invalid tuner parameter");
                if(key=="divisions")p.tuner->divisions=int(std::clamp(std::round(value),5.,96.));
                else if(key=="reference_hz")p.tuner->reference=std::clamp(value,400.,480.);
                else throw std::runtime_error("Unknown tuner parameter");
                h.reply=h.status().dump();return h.reply.c_str();
            }
            if(!p.stock)throw std::runtime_error("Not a stock EQ insert");
            const auto key=q.at("parameter").get<std::string>();const double value=q.at("value");
            if(!std::isfinite(value))throw std::runtime_error("Invalid EQ parameter");
            if(key=="linear_phase"){
                if(value!=0.&&value!=1.)throw std::runtime_error("Invalid EQ phase mode");
                if(value==1.)LShapingSystemLogic::PrepareLinear(*p.stock);
                p.stockControls.linearPhase=value==1.;p.stock->linearPhase.store(value==1.);h.reset(p);
            }else if(key=="gain_db"){p.stockControls.gainDb=std::clamp(float(value),-24.f,24.f);p.stock->gainDb.store(p.stockControls.gainDb);}
            else if(key=="low_slope"||key=="high_slope"){
                const std::array<int,7> slopes{{6,12,18,24,30,36,48}};
                if(std::find(slopes.begin(),slopes.end(),value)==slopes.end())throw std::runtime_error("Invalid EQ slope");
                const unsigned edge=key=="high_slope"?1:0;
                p.stockControls.slopes[edge]=int(value);p.stock->bands[edge].slopeDbOct.store(int(value));
            }else if(key=="low_hz"||key=="high_hz"){
                const float upper=std::min(20000.f,h.ctx.sampleRate*.475f);
                const int edge=key=="high_hz"?1:0;
                const float floor=edge?std::min(p.stockControls.hz[0]*1.01f,upper):20.f;
                const float ceiling=edge?upper:std::min(p.stockControls.hz[1]/1.01f,upper/1.01f);
                p.stockControls.hz[edge]=std::clamp(float(value),floor,std::max(floor,ceiling));
                p.stock->bands[edge].frequencyHz.store(p.stockControls.hz[edge]);
            }else throw std::runtime_error("Unknown EQ parameter");
        }else if(op=="read_automation"){
            // Sample only the armed control. No controller queries, editor
            // calls, or metadata enumeration belong in an audio callback.
            auto& p=h.find(q.at("id"));
            const auto id=q.at("parameter").get<uint32_t>();
            double value=-1.;
            if(p.stock){
                value=p.stockControls.normalized(id,h.ctx.sampleRate);
            }else if(p.mirror){
                if(p.mirror->hasEditor()){
                    value=p.mirror->control({{"op","read_editor_parameter"},{"id",id}}).get<double>();
                }else{
                    for(const auto& param:p.mirror->params)if(param.at("id")==id){value=param.at("value").get<double>();break;}
                }
            }else if(p.vst && p.vst->controller){
                value=p.vst->controller->getParamNormalized(id);
                for(const auto& info:p.inlineParameters)if(info.id==id&&info.pending){value=info.authored;break;}
            }else if(p.clap)value=ClapSystemLogic::GetNormalizedParam(*p.clap,id);
            else if(p.au)value=AudioUnitSystemLogic::GetNormalizedParam(*p.au,id);
            h.reply=Json({{"value",value}}).dump();return h.reply.c_str();
        }else if(op=="automation_catalog"){
            Json devices=Json::array();
            // Chain labels come from status, keeping this independent of the
            // preamp owner's internal representation. Cardinal excludes preamps.
            const auto status=h.status();
            for(auto row:status.at("inserts")){
                if(row.value("chain",std::string("playback"))!="playback")continue;
                auto& p=h.find(row.at("id"));
                row["parameters"]=p.mirror?p.mirror->control({{"op","parameters"}}):CardinalAutomation::parameters(p);
                row["label"]=(p.instrument()?"I:":"")+CardinalAutomation::compact(p.descriptor.name,p.instrument()?8:10);
                row["chain"]="playback";devices.push_back(std::move(row));
            }
            h.reply=Json({{"devices",devices}}).dump();return h.reply.c_str();
        }else if(op=="parameter"){
            auto& selected=h.find(q.at("id"));const auto id=q.at("parameter").get<uint32_t>();const auto value=q.at("value").get<double>();
            if(selected.mirror){if(!ww_stock_set(selected.mirror->device,id,value,true))throw std::runtime_error("Invalid stock parameter");selected.mirror->refresh();}
            else CardinalAutomation::set(selected,id,value);
            for(auto& parameter:selected.inlineParameters)if(parameter.id==id){parameter.authored=value;parameter.pending=true;break;}
        }else if(op=="load_deck"){
            auto& p=h.find(q.at("id"));if(!p.mirror)throw std::runtime_error("Select a Vinyl Sim insert");
            p.mirror->control({{"op","sample"},{"path",q.at("path")},{"deck",q.at("deck")}});
        }else if(op=="save"||op=="save_preset"||op=="restore"){
            auto& p=h.find(q.at("id"));std::vector<uint8_t> data;bool ok=false;
            if(op!="restore"){
                if(p.mirror){data=p.mirror->control({{"op","save"}}).get<std::vector<uint8_t>>();ok=true;}
                else if(p.sidechain){auto state=p.sidechain->state().dump();data.assign(state.begin(),state.end());ok=true;}
                else if(p.balancePan){auto state=p.balancePan->state().dump();data.assign(state.begin(),state.end());ok=true;}
                else if(p.vu){auto state=p.vu->state().dump();data.assign(state.begin(),state.end());ok=true;}
                else if(p.tuner){auto state=p.tuner->state().dump();data.assign(state.begin(),state.end());ok=true;}
                else if(p.stock){auto state=p.stockControls.serialize().dump();data.assign(state.begin(),state.end());ok=true;}
                else ok=p.vst?Vst3SystemLogic::SaveState(*p.vst,data):p.clap?ClapSystemLogic::SaveState(*p.clap,data):AudioUnitSystemLogic::SaveState(*p.au,data);
                if(!ok)throw std::runtime_error("Plugin does not support state save");
                if(p.vst&&!p.inlineKind.empty()){
                    // A stopped transport may not have consumed the controller's
                    // pending edits. Save those authored values without calling
                    // the audio processor from the control thread.
                    Json values=Json::array();
                    for(const auto& info:p.inlineParameters){
                        // A preset captures the current sound; a project preserves authored automation baselines.
                        const double value=op=="save_preset"&&!info.pending?p.vst->controller->getParamNormalized(info.id):info.authored;
                        if(!std::isfinite(value)||value<0.||value>1.)throw std::runtime_error("Invalid inline parameter state");
                        values.push_back({info.id,value});
                    }
                    const auto envelope=Json({{"mirror_inline_state",1},{"plugin_id",p.descriptor.uniqueId},{"component_state",data},{"parameters",values}}).dump();
                    if(envelope.size()>16*1024*1024)throw std::runtime_error("Inline plugin state exceeds 16 MiB");
                    data.assign(envelope.begin(),envelope.end());
                }
                h.reply=Json({{"state",data},{"format",(p.mirror||p.stock||p.vu||p.tuner||p.balancePan||p.sidechain)?"Stock":Host::format(p.descriptor.format)},{"plugin_id",p.descriptor.uniqueId}}).dump();return h.reply.c_str();
            }
            data=q.at("state").get<std::vector<uint8_t>>();if(data.size()>16*1024*1024)throw std::runtime_error("Plugin state exceeds 16 MiB");
            Json inlineValues=Json::array();
            if(p.vst){
                const auto envelope=Json::parse(data,nullptr,false);
                if(envelope.is_object()&&envelope.contains("mirror_inline_state")){
                    if(envelope.at("mirror_inline_state")!=1||envelope.value("plugin_id","")!=p.descriptor.uniqueId)
                        throw std::runtime_error("Inline plugin state identity mismatch");
                    inlineValues=envelope.at("parameters");
                    if(!inlineValues.is_array()||inlineValues.size()>512)throw std::runtime_error("Invalid inline parameter state");
                    std::vector<uint32_t> seen;
                    for(const auto& item:inlineValues){
                        if(!item.is_array()||item.size()!=2)throw std::runtime_error("Invalid inline parameter record");
                        const auto id=item.at(0).get<uint32_t>();const auto value=item.at(1).get<double>();
                        if(!std::isfinite(value)||value<0.||value>1.||std::find(seen.begin(),seen.end(),id)!=seen.end()
                            ||std::find(p.vst->writableParameters.begin(),p.vst->writableParameters.end(),id)==p.vst->writableParameters.end())
                            throw std::runtime_error("Invalid inline parameter value or identity");
                        seen.push_back(id);
                    }
                    data=envelope.at("component_state").get<std::vector<uint8_t>>();
                    if(data.size()>16*1024*1024)throw std::runtime_error("Plugin state exceeds 16 MiB");
                }
            }
            if(p.mirror){p.mirror->bypassed.store(p.mirror->control({{"op","restore"},{"state",data}}).get<bool>());p.mirror->refresh();ok=true;}
            else if(p.sidechain){p.sidechain->restore(Json::parse(data));ok=true;}
            else if(p.balancePan){p.balancePan->restore(Json::parse(data));ok=true;}
            else if(p.vu){p.vu->restore(Json::parse(data));ok=true;}
            else if(p.tuner){p.tuner->restore(Json::parse(data));ok=true;}
            else if(p.stock){LShapingSystemLogic::Deserialize(*p.stock,Json::parse(data));p.stockControls.capture(*p.stock);ok=true;}
            else ok=p.vst?Vst3SystemLogic::LoadState(*p.vst,data.data(),data.size()):p.clap?ClapSystemLogic::LoadState(*p.clap,data.data(),data.size()):AudioUnitSystemLogic::LoadState(*p.au,data.data(),data.size());
            if(!ok)throw std::runtime_error("Plugin rejected state");
            for(auto& parameter:p.inlineParameters){parameter.authored=p.vst->controller->getParamNormalized(parameter.id);parameter.pending=false;}
            for(const auto& item:inlineValues){
                const auto id=item.at(0).get<uint32_t>();const auto value=item.at(1).get<double>();
                CardinalAutomation::set(p,id,value);
                for(auto& parameter:p.inlineParameters)if(parameter.id==id){parameter.authored=value;parameter.pending=true;break;}
            }
            h.reset(p);
        }else if(op=="prepare_rate"){
            h.rate(q.at("sample_rate").get<double>());
        }else if(op=="tick"){
            ClapSystemLogic::UpdateMainThread(h.ctx);
            for(auto& p:h.inserts)if(p.vst)
                if(!Vst3SystemLogic::Service(h.ctx,*p.vst))throw std::runtime_error("VST3 restart failed; reload the insert");
        }else if(op!="status")throw std::runtime_error("Unknown plugin operation");
        // SDK latency queries and delay storage allocation never run in process().
        for(auto& p:h.inserts){if(p.au)AudioUnitSystemLogic::RefreshLatency(*p.au);p.prepareLatency();}
        h.reply=h.status().dump();
    }catch(const std::exception& e){h.reply=Json({{"error",e.what()}}).dump();}
    catch(...){h.reply="{\"error\":\"Native plugin exception\"}";}
    return h.reply.c_str();
}
extern "C" bool ww_plugins_automate(void* opaque,uint64_t insert,uint32_t parameter,double value){
    if(!opaque||!std::isfinite(value)||value<0.||value>1.)return false;
    try{auto& p=static_cast<Host*>(opaque)->find(insert);
        if(p.stock){
            return StockEqAutomation::automate(*p.stock,parameter,value,static_cast<Host*>(opaque)->ctx.sampleRate);
        }
        if(p.mirror)return ww_stock_set(p.mirror->device,parameter,value,false);
        if(p.vst)return Vst3SystemLogic::Automate(*p.vst,parameter,value);
        if(p.clap)return ClapSystemLogic::QueueNormalizedParam(*p.clap,parameter,value);
        if(p.au)return AudioUnitSystemLogic::SetNormalizedParam(*p.au,parameter,value);
    }catch(...){}
    return false;
}
extern "C" bool ww_plugins_reset_stock_automation(void* opaque,const char* track){
    if(!opaque||!track)return false;
    auto& host=*static_cast<Host*>(opaque);
    for(auto& p:host.inserts)if(p.track==track&&p.chain=="playback"){if(p.stock)p.stockControls.apply(*p.stock);if(p.mirror&&!ww_stock_reset_automation(p.mirror->device))return false;}
    return true;
}
static bool processChain(void* opaque,const char* track,float* left,float* right,int frames,
    double rate,int64_t start,double bpm,double quarters,int numerator,int denominator,const float* desired,const char* chainName,int discontinuity,const double* tunedData,int tunedCount,double bend=0.,uint64_t graphLatency=0,const double* clockRows=nullptr,int clockCount=0,int wheel=0){
    auto& h=*static_cast<Host*>(opaque);
    try{
        // Device-rate changes belong to main-thread prepare_rate/add commands.
        // A render worker must never call setupProcessing or main-thread CLAP hooks.
        if(wheel<0||wheel>127||frames<1||frames>2048||rate!=h.ctx.sampleRate||!std::isfinite(bend)||std::abs(bend)>2.)return false;
        const std::string chain=chainName?chainName:"playback";
        if(chain!="playback"&&chain!="preamp")return false;
        const std::string clockKey=chain+"\x1f"+track;
        auto next=h.nextFrame.find(clockKey);
        if(discontinuity>0||(discontinuity<0&&next!=h.nextFrame.end()&&next->second!=start))
            for(auto& p:h.inserts)if(p.track==track&&p.chain==chain)h.reset(p);
        std::array<float,128> held{};std::copy_n(desired,128,held.data());
        if(tunedCount<0||tunedCount>128||(tunedCount&&!tunedData))return false;
        std::vector<Microtonal::Voice> tuned;tuned.reserve(tunedCount);
        for(int i=0;i<tunedCount;i++){const double* v=tunedData+i*5;
            if(!std::isfinite(v[0])||!std::isfinite(v[1])||!std::isfinite(v[2])||!std::isfinite(v[3])||!std::isfinite(v[4])||v[1]<0||v[1]>127)return false;
            tuned.push_back({uint64_t(v[0]),int(v[1]),v[2],float(v[3]),uint64_t(v[4])});}
        // Unsupported instruments fail explicitly instead of rounding pitches.
        for(auto& p:h.inserts)if(p.track==track&&p.chain==chain&&p.instrument()&&!tuned.empty()){
            if(p.au)return false;
            if(p.clap&&ClapSystemLogic::TuningOutput(*p.clap,0)==Microtonal::Output::Off)return false;
        }
        if(bend!=0.) for(auto& p:h.inserts)if(p.track==track&&p.chain==chain&&p.instrument()&&p.vst&&p.vst->channelPitchBend==Steinberg::Vst::kNoParamId)return false;
        h.ctx.continuousSamples=h.continuousFrames[clockKey];
        if(graphLatency>16777216||!std::isfinite(bpm)||bpm<=0||!std::isfinite(quarters))return false;
        if(clockCount<0||clockCount>128||(clockCount&&!clockRows))return false;
        for(int i=0;i<clockCount;++i){const double* c=clockRows+i*6;
            for(int j=0;j<6;++j)if(!std::isfinite(c[j]))return false;
            if(c[0]<0||c[0]>16777216||std::floor(c[0])!=c[0]||c[1]<-9.e15||c[1]>9.e15||std::floor(c[1])!=c[1]||c[2]<=0||c[4]<1||c[4]>32||c[5]<1||c[5]>32)return false;
        }
        h.ctx.processClockBpm=bpm;h.ctx.processClockQuarterNotes=quarters;
        h.ctx.processClockNumerator=numerator;h.ctx.processClockDenominator=denominator;
        std::copy_n(left,frames,h.a.data());std::copy_n(right,frames,h.b.data());
        float* il=h.a.data();float* ir=h.b.data();float* ol=h.c.data();float* or_=h.d.data();
        uint64_t requiredLatency=graphLatency;
        // Validate the complete map before processing any insert: a rejected
        // graph must not advance only the first half of a chain's DSP state.
        for(const auto& p:h.inserts){if(p.track!=track||p.chain!=chain)continue;
            if(!p.latencyValid||requiredLatency>16777216)return false;
            if(clockCount){bool found=false;for(int i=0;i<clockCount;++i)found|=clockRows[i*6]==double(requiredLatency);if(!found)return false;}
            requiredLatency+=p.latencyFrames;
        }
        uint64_t upstream=graphLatency;
        std::array<float,2048> dryLeft{},dryRight{};
        for(auto& p:h.inserts){if(p.track!=track||p.chain!=chain)continue;
            if(upstream>16777216||start<std::numeric_limits<int64_t>::min()+int64_t(upstream))return false;
            int64_t inputTime=start-int64_t(upstream);
            h.ctx.processClockBpm=bpm;
            h.ctx.processClockQuarterNotes=quarters-double(upstream)*bpm/(60.*rate);
            h.ctx.processClockNumerator=numerator;h.ctx.processClockDenominator=denominator;
            if(clockCount){
                const double* mapped=nullptr;
                for(int i=0;i<clockCount;++i)if(clockRows[i*6]==double(upstream)){mapped=clockRows+i*6;break;}
                if(!mapped)return false;
                inputTime=int64_t(mapped[1]);h.ctx.processClockBpm=mapped[2];h.ctx.processClockQuarterNotes=mapped[3];
                h.ctx.processClockNumerator=int(mapped[4]);h.ctx.processClockDenominator=int(mapped[5]);
            }
            // Feed this even while wet, so bypass never jumps forward in time.
            for(int i=0;i<frames;++i){
                if(p.dryDelay.empty()){dryLeft[i]=il[i];dryRight[i]=ir[i];}
                else {auto& delayed=p.dryDelay[p.dryPosition];dryLeft[i]=delayed[0];dryRight[i]=delayed[1];delayed={il[i],ir[i]};p.dryPosition=(p.dryPosition+1)%p.dryDelay.size();}
            }
            h.ctx.processPitchBend = (p.bendActive || bend!=0.) ? std::clamp(0.5+bend/4.,0.,1.) : -1.;
            p.bendActive = bend!=0.;
            const int currentWheel=p.instrument()&&!p.bypass().load()?wheel:0;
            h.ctx.processModulation=(currentWheel!=p.lastWheel || (discontinuity>0 && currentWheel))?currentWheel:-1;
            p.lastWheel=currentWheel;
            std::fill_n(ol,frames,0);std::fill_n(or_,frames,0);bool ok=false;
            if(p.mirror){if(p.instrument()&&p.bypass().load()){ok=true;}else if(!p.mirror->process(il,ir,ol,or_,frames,held.data()))return false;else ok=true;}
            else if(p.sidechain){p.sidechain->process(il,ir,ol,or_,frames,rate);ok=true;}
            else if(p.balancePan){p.balancePan->process(il,ir,ol,or_,frames,rate);ok=true;}
            else if(p.vu){
                p.vu->process(il,ir,ol,or_,frames,rate);ok=true;
            }
            else if(p.tuner){
                p.tuner->process(il,ir,frames,rate);
                std::copy_n(il,frames,ol);std::copy_n(ir,frames,or_);ok=true;
            }
            else if(p.stock){
                const auto badCoefficients=p.stock->realtime.invalidCoefficientSets,badSamples=p.stock->realtime.invalidSamples;
                std::copy_n(il,frames,ol);std::copy_n(ir,frames,or_);
                LShapingSystemLogic::ProcessStereo(*p.stock,ol,or_,frames,rate,LShapingSystemLogic::ProcessingPath::Realtime);
                // Recovery keeps standalone DSP finite; a rendered/exported
                // block must not silently accept substituted audio or filters.
                if(p.stock->realtime.invalidCoefficientSets!=badCoefficients||p.stock->realtime.invalidSamples!=badSamples)return false;
                ok=true;
            }
            else if(p.vst)ok=Vst3SystemLogic::Process(h.ctx,*p.vst,il,ir,ol,or_,frames,inputTime,true,held,p.held,&tuned);
            else if(p.clap)ok=p.instrument()?ClapSystemLogic::ProcessInstrument(h.ctx,*p.clap,ol,or_,frames,inputTime,true,held,p.held,&tuned,0)
                :ClapSystemLogic::ProcessEffect(h.ctx,*p.clap,il,ir,ol,or_,frames,inputTime,true);
            else ok=p.instrument()?AudioUnitSystemLogic::ProcessInstrument(h.ctx,*p.au,ol,or_,frames,inputTime,true,held,p.held,&tuned,0)
                :AudioUnitSystemLogic::ProcessEffect(h.ctx,*p.au,il,ir,ol,or_,frames,inputTime,true);
            if(!p.instrument()&&((!p.balancePan&&!p.sidechain&&p.bypass().load(std::memory_order_relaxed))||!ok)){
                std::copy_n(dryLeft.data(),frames,ol);std::copy_n(dryRight.data(),frames,or_);ok=true;
            }
            if(ok||p.instrument()){std::swap(il,ol);std::swap(ir,or_);}
            upstream+=p.latencyFrames;
        }
        for(int i=0;i<frames;++i){left[i]=std::isfinite(il[i])?il[i]:0;right[i]=std::isfinite(ir[i])?ir[i]:0;}
        h.nextFrame[clockKey]=start+frames;h.continuousFrames[clockKey]+=frames;return true;
    }catch(...){std::fill_n(left,std::max(0,frames),0);std::fill_n(right,std::max(0,frames),0);return false;}
}


extern "C" uint64_t ww_plugins_latency_frames(void* opaque,const char* track,const char* chain){
    if(!opaque||!track||!chain)return 0;
    uint64_t total=0;for(const auto& p:static_cast<Host*>(opaque)->inserts)if(p.track==track&&p.chain==chain){if(!p.latencyValid)return std::numeric_limits<uint64_t>::max();total+=p.latencyFrames;}
    return total;
}
// The caller owns the historical tempo/loop map. Each row is keyed by total
// upstream latency and supplies the exact transport at that audio sample.
extern "C" bool ww_plugins_process_chain_timeline_mapped(void* p,const char* t,float* l,float* r,int n,double rate,int64_t start,double bpm,double quarters,int numerator,int denominator,const float* held,const char* chain,int discontinuity,uint64_t latency,const double* clocks,int count){
    return processChain(p,t,l,r,n,rate,start,bpm,quarters,numerator,denominator,held,chain,discontinuity,nullptr,0,0.,latency,clocks,count);
}
extern "C" bool ww_plugins_process_bent_timeline_mapped(void* p,const char* t,float* l,float* r,int n,double rate,int64_t start,double bpm,double quarters,int numerator,int denominator,const float* held,int discontinuity,const double* tuned,int count,double bend,uint64_t latency,const double* clocks,int clockCount,int wheel){
    return processChain(p,t,l,r,n,rate,start,bpm,quarters,numerator,denominator,held,"playback",discontinuity,tuned,count,bend,latency,clocks,clockCount,wheel);
}
extern "C" bool ww_plugins_process_chain_timeline_compensated(void* p,const char* t,float* l,float* r,int n,double rate,int64_t start,double bpm,double quarters,int numerator,int denominator,const float* held,const char* chain,int discontinuity,uint64_t latency){
    return processChain(p,t,l,r,n,rate,start,bpm,quarters,numerator,denominator,held,chain,discontinuity,nullptr,0,0.,latency);
}
extern "C" bool ww_plugins_process_bent_timeline_compensated(void* p,const char* t,float* l,float* r,int n,double rate,int64_t start,double bpm,double quarters,int numerator,int denominator,const float* held,int discontinuity,const double* tuned,int count,double bend,uint64_t latency){
    return processChain(p,t,l,r,n,rate,start,bpm,quarters,numerator,denominator,held,"playback",discontinuity,tuned,count,bend,latency);
}
extern "C" bool ww_plugins_process_chain_timeline(void* p,const char* t,float* l,float* r,int n,double rate,int64_t start,double bpm,double quarters,int numerator,int denominator,const float* held,const char* chain,int discontinuity){
    return processChain(p,t,l,r,n,rate,start,bpm,quarters,numerator,denominator,held,chain,discontinuity,nullptr,0);
}
extern "C" bool ww_plugins_process_tuned_timeline(void* p,const char* t,float* l,float* r,int n,double rate,int64_t start,double bpm,double quarters,int numerator,int denominator,const float* held,int discontinuity,const double* tuned,int count){
    return processChain(p,t,l,r,n,rate,start,bpm,quarters,numerator,denominator,held,"playback",discontinuity,tuned,count);
}

extern "C" bool ww_plugins_process_bent_timeline(void* p,const char* t,float* l,float* r,int n,double rate,int64_t start,double bpm,double quarters,int numerator,int denominator,const float* held,int discontinuity,const double* tuned,int count,double bend){
    return processChain(p,t,l,r,n,rate,start,bpm,quarters,numerator,denominator,held,"playback",discontinuity,tuned,count,bend);
}

// Preserve both original and loop-aware playback ABIs. Capture owns a separate
// chain/clock and never resets or advances playback insert state.
extern "C" bool ww_plugins_process_timeline(void* opaque,const char* track,float* left,float* right,int frames,
    double rate,int64_t start,double bpm,double quarters,int numerator,int denominator,const float* held,int discontinuity){
    return ww_plugins_process_chain_timeline(opaque,track,left,right,frames,rate,start,bpm,quarters,numerator,denominator,held,"playback",discontinuity);
}
extern "C" bool ww_plugins_process(void* opaque,const char* track,float* left,float* right,int frames,
    double rate,int64_t start,double bpm,double quarters,int numerator,int denominator,const float* held){
    return ww_plugins_process_timeline(opaque,track,left,right,frames,rate,start,bpm,quarters,numerator,denominator,held,-1);
}

@interface WWPluginMenuTarget : NSObject
@property NSInteger selected;
-(void)choose:(NSMenuItem*)item;
@end
@implementation WWPluginMenuTarget
-(void)choose:(NSMenuItem*)item{self.selected=item.tag;}
@end
static NSMenu* WWBuildMenu(const Json& entries,WWPluginMenuTarget* target,int depth,int& count){
    if(!entries.is_array()||depth>4)return nil;
    NSMenu* menu=[[NSMenu alloc]initWithTitle:@"Track"];
    menu.autoenablesItems=NO;
    for(const auto& entry:entries){
        if(++count>256)return nil;
        NSMenuItem* item=[[NSMenuItem alloc]initWithTitle:[NSString stringWithUTF8String:entry.at("label").get<std::string>().c_str()] action:@selector(choose:) keyEquivalent:@""];
        item.target=target;item.tag=entry.value("value",-1);item.enabled=entry.value("enabled",true);
        if(entry.value("checked",false))item.state=NSControlStateValueOn;
        if(entry.contains("color")&&entry["color"].is_number_unsigned()){
            auto color=entry["color"].get<uint32_t>();
            if(color<=0xffffff){NSImage* swatch=[[NSImage alloc]initWithSize:NSMakeSize(14,14)];[swatch lockFocus];
                [[NSColor colorWithSRGBRed:((color>>16)&255)/255. green:((color>>8)&255)/255. blue:(color&255)/255. alpha:1]setFill];
                [[NSBezierPath bezierPathWithRoundedRect:NSMakeRect(1,1,12,12) xRadius:2 yRadius:2]fill];[swatch unlockFocus];item.image=swatch;}
        }
        if(entry.contains("children")){NSMenu* child=WWBuildMenu(entry["children"],target,depth+1,count);if(!child)return nil;item.submenu=child;}
        [menu addItem:item];
    }
    return menu;
}
// OS popup only; all sockets and plugs remain actual Blender geometry.
extern "C" int ww_plugins_menu(const char* rows){@autoreleasepool{
    try{auto entries=Json::parse(rows);
        WWPluginMenuTarget* target=[WWPluginMenuTarget new];target.selected=-1;
        int count=0;NSMenu* menu=WWBuildMenu(entries,target,0,count);if(!menu)return -1;
        [menu popUpMenuPositioningItem:nil atLocation:[NSEvent mouseLocation] inView:nil];return int(target.selected);
    }catch(...){return -1;}
}}

// Text entry for the existing audio-lane Rename action; Return accepts and
// Escape cancels without mutating the document. UI/control-thread only.
extern "C" const char* ww_plugins_text_entry(const char* request){@autoreleasepool{
    static thread_local std::string reply;
    try{
        auto q=Json::parse(request);NSAlert* alert=[NSAlert new];
        alert.messageText=[NSString stringWithUTF8String:q.value("title","RENAME LANE").c_str()];
        if(q.contains("message"))alert.informativeText=[NSString stringWithUTF8String:q.value("message","").c_str()];
        bool multiline=q.value("multiline",false);
        NSTextField* field=nil;NSTextView* editor=nil;
        if(multiline){
            NSScrollView* scroll=[[NSScrollView alloc] initWithFrame:NSMakeRect(0,0,600,280)];
            scroll.hasVerticalScroller=YES;scroll.borderType=NSBezelBorder;
            editor=[[NSTextView alloc] initWithFrame:scroll.bounds];editor.richText=NO;
            editor.font=[NSFont monospacedSystemFontOfSize:14 weight:NSFontWeightRegular];
            editor.automaticQuoteSubstitutionEnabled=NO;editor.automaticDashSubstitutionEnabled=NO;
            editor.automaticTextReplacementEnabled=NO;editor.continuousSpellCheckingEnabled=NO;
            editor.string=[NSString stringWithUTF8String:q.value("value","").c_str()];
            scroll.documentView=editor;alert.accessoryView=scroll;
        }else{
            field=[[NSTextField alloc] initWithFrame:NSMakeRect(0,0,252,25)];
            field.stringValue=[NSString stringWithUTF8String:q.value("value","").c_str()];alert.accessoryView=field;
        }
        [alert addButtonWithTitle:@"Save"];[alert addButtonWithTitle:@"Cancel"];
        [alert.window setInitialFirstResponder:multiline?(NSResponder*)editor:(NSResponder*)field];
        if([alert runModal]==NSAlertFirstButtonReturn)reply=Json({{"name",std::string((multiline?editor.string:field.stringValue).UTF8String?:"")}}).dump();
        else reply=Json({{"cancelled",true}}).dump();
    }catch(...){reply=Json({{"cancelled",true}}).dump();}
    return reply.c_str();
}}
