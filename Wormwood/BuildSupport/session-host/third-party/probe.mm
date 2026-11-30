// Installed plug-in smoke probe: no editor, audio device, or user project.
#import <Cocoa/Cocoa.h>
#include "Bridge.h"
#include "json.hpp"
#include <algorithm>
#include <array>
#include <chrono>
#include <cmath>
#include <filesystem>
#include <iostream>
#include <fstream>
#include <stdexcept>
using Json=nlohmann::json;
static void require(bool okay,const char* why){if(!okay)throw std::runtime_error(why);}
struct Host {
 void* value=ww_plugins_create();
 Host(){require(value,"host allocation failed");}
 ~Host(){ww_plugins_destroy(value);}
 Json command(Json q){auto result=Json::parse(ww_plugins_command(value,q.dump().c_str()));if(result.contains("error"))throw std::runtime_error(result["error"].get<std::string>());return result;}
};
int main(int argc,char**argv){@autoreleasepool{
 try{
  require(argc==5||argc==6,"usage: probe root isolated-user-root plugin-name instrument|effect [private-fixture]");[NSApplication sharedApplication];
  const bool instrument=std::string(argv[4])=="instrument";const std::string name=argv[3],kind=instrument?"midi":"audio";Host source,copy;
  auto scan=[&](Host& host){const auto s=host.command({{"op","scan"},{"root",argv[1]},{"user_root",argv[2]}});for(const auto& row:s["catalog"])if(row["name"]==name&&row["format"]=="VST3"){require(row["instrument"].get<bool>()==instrument,"unexpected plugin type");return row["index"].get<int>();}throw std::runtime_error("selected plugin not discovered");};
  auto add=[&](Host& host,int index){auto s=host.command({{"op","add"},{"index",index},{"track","probe"},{"track_kind",kind},{"sample_rate",48000}});return s["inserts"].back()["id"].get<uint64_t>();};
  const auto sourceId=add(source,scan(source));auto saved=source.command({{"op","save"},{"id",sourceId}});
  const auto copyId=add(copy,scan(copy));copy.command({{"op","restore"},{"id",copyId},{"state",saved["state"]}});
  std::array<float,256> left{},right{},before{};std::array<float,128> held{};std::vector<double> times;double peak=0,difference=0;
  for(int block=0;block<240;++block){const int64_t at=int64_t(block)*left.size();held.fill(0);if(instrument&&block<160)held[60]=.7f;
   for(size_t i=0;i<left.size();++i)left[i]=right[i]=instrument?0.f:.05f*std::sin(float(at+i)*2.f*3.141592653589793f*220.f/48000.f);before=left;
   const auto start=std::chrono::steady_clock::now();const bool ok=ww_plugins_process_timeline(copy.value,"probe",left.data(),right.data(),int(left.size()),48000.,at,120.,double(at)/24000.,4,4,held.data(),block==0?1:0);
   times.push_back(std::chrono::duration<double,std::milli>(std::chrono::steady_clock::now()-start).count());require(ok,"processing failed");
   for(size_t i=0;i<left.size();++i){require(std::isfinite(left[i])&&std::isfinite(right[i]),"nonfinite output");peak=std::max(peak,double(std::max(std::abs(left[i]),std::abs(right[i]))));difference=std::max(difference,double(std::abs(left[i]-before[i])));}
   if(block%24==0)copy.command({{"op","tick"}});
  }
  require(peak>.00001,"no nonzero output");require(difference>.00001,"output unchanged from input");
  require(source.command({{"op","save"},{"id",sourceId}})["state"]==saved["state"],"source insert state changed during clone processing");
  if(argc==6){
   std::ifstream input(std::filesystem::path(argv[1])/"output/session-host/remote-plugin-fixture.wormwood");Json project;input>>project;
   auto rows=source.command({{"op","status"}})["inserts"];require(rows.size()==1,"fixture source insert mismatch");auto row=rows[0];row["track"]=instrument?"midi":"audio";row["owner_kind"]=kind;row["saved_state"]=saved["state"];project["plugins"]=Json::array({row});
   std::ofstream file(argv[5]);file<<project.dump();require(bool(file),"private fixture write failed");
  }
  std::sort(times.begin(),times.end());std::cout<<Json({{"plugin",name},{"format","VST3"},{"kind",kind},{"blocks",times.size()},{"sample_rate",48000},{"block_frames",256},{"nonzero_output",true},{"output_changed",true},{"source_state_unchanged",true},{"peak",peak},{"max_difference",difference},{"cpu_block_ms_p50",times[times.size()/2]},{"cpu_block_ms_max",times.back()},{"editor_tested",false},{"audio_device_tested",false}}).dump()<<std::endl;
  return 0;
 }catch(const std::exception&e){std::cerr<<"probe failed: "<<e.what()<<std::endl;return 1;}
}}
