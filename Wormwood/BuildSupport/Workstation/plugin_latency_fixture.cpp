// Deterministic diagnostic CLAP effects: reported delay and transport-driven gate.
#include <clap/clap.h>
#include <cstring>
#include <cmath>
struct Instance {clap_plugin_t p{}; int kind=0,pos=0,delay=4800; bool longer=false; const clap_host_t* host=nullptr; double rate=48000; float ring[2][9600]{};};
static const char* features[]={CLAP_PLUGIN_FEATURE_AUDIO_EFFECT,nullptr};
static const clap_plugin_descriptor_t descs[]={
 {CLAP_VERSION,"audit.delay","Audit 100ms Delay","Audit","","","","1","",features},
 {CLAP_VERSION,"audit.gate","Audit Tempo Gate","Audit","","","","1","",features}};
static const clap_plugin_audio_ports_t ports={[](const clap_plugin_t*,bool)->uint32_t{return 1;},[](const clap_plugin_t*,uint32_t n,bool,clap_audio_port_info_t*o){if(n)return false;*o={};o->id=0;o->channel_count=2;o->flags=CLAP_AUDIO_PORT_IS_MAIN;o->port_type=CLAP_PORT_STEREO;o->in_place_pair=0;return true;}};
static const clap_plugin_latency_t latency={[](const clap_plugin_t*p)->uint32_t{auto*i=(Instance*)p->plugin_data;return i->kind?0:i->delay;}};
static const clap_plugin_params_t params=[] {
 clap_plugin_params_t x{};
 x.count=[](const clap_plugin_t*p)->uint32_t{return ((Instance*)p->plugin_data)->kind?0:1;};
 x.get_info=[](const clap_plugin_t*,uint32_t n,clap_param_info_t*i){if(n)return false;*i={};i->id=0;i->flags=CLAP_PARAM_IS_AUTOMATABLE;strcpy(i->name,"Double latency");i->min_value=0;i->max_value=1;return true;};
 x.get_value=[](const clap_plugin_t*p,clap_id,double*v){*v=((Instance*)p->plugin_data)->longer?1:0;return true;};
 return x;
}();
static const clap_plugin_factory_t factory={[](const clap_plugin_factory_t*)->uint32_t{return 2;},[](const clap_plugin_factory_t*,uint32_t n)->const clap_plugin_descriptor_t*{return n<2?&descs[n]:nullptr;},[](const clap_plugin_factory_t*,const clap_host_t*host,const char*id)->const clap_plugin_t*{
 int k=!strcmp(id,descs[0].id)?0:!strcmp(id,descs[1].id)?1:-1;if(k<0)return nullptr;
 auto*i=new Instance;i->kind=k;i->host=host;auto&p=i->p;p.desc=&descs[k];p.plugin_data=i;
 p.init=[](const clap_plugin_t*){return true;};p.destroy=[](const clap_plugin_t*p){delete (Instance*)p->plugin_data;};
 p.activate=[](const clap_plugin_t*p,double rate,uint32_t,uint32_t){auto*i=(Instance*)p->plugin_data;i->rate=rate;i->delay=i->longer?9600:4800;i->pos=0;memset(i->ring,0,sizeof(i->ring));return true;};p.deactivate=[](const clap_plugin_t*){};
 p.start_processing=[](const clap_plugin_t*){return true;};p.stop_processing=p.deactivate;
 p.reset=[](const clap_plugin_t*p){auto*i=(Instance*)p->plugin_data;i->pos=0;memset(i->ring,0,sizeof(i->ring));};
 p.process=[](const clap_plugin_t*p,const clap_process_t*c)->clap_process_status {auto*i=(Instance*)p->plugin_data;
 if(!i->kind&&c->in_events)for(uint32_t n=0;n<c->in_events->size(c->in_events);++n){const auto*e=c->in_events->get(c->in_events,n);
  if(e->space_id==CLAP_CORE_EVENT_SPACE_ID&&e->type==CLAP_EVENT_PARAM_VALUE){const auto*v=(const clap_event_param_value_t*)e;if(v->param_id==0&&(v->value>=.5)!=i->longer){i->longer=v->value>=.5;i->host->request_restart(i->host);}}}
 double beat=c->transport?double(c->transport->song_pos_beats)/CLAP_BEATTIME_FACTOR:0;double tempo=c->transport?c->transport->tempo:120;
 for(unsigned n=0;n<c->frames_count;n++) {double b=beat+n*tempo/(60*i->rate);float gate=b-floor(b)<0.5?0:1;
 for(int ch=0;ch<2;ch++){float x=c->audio_inputs[0].data32[ch][n];float y=x*gate;if(!i->kind){y=i->ring[ch][i->pos];i->ring[ch][i->pos]=x;}c->audio_outputs[0].data32[ch][n]=y;}if(!i->kind)i->pos=(i->pos+1)%i->delay;}
 return CLAP_PROCESS_CONTINUE;};
 p.get_extension=[](const clap_plugin_t*,const char*id)->const void*{if(!strcmp(id,CLAP_EXT_PARAMS))return &params;if(!strcmp(id,CLAP_EXT_AUDIO_PORTS))return &ports;if(!strcmp(id,CLAP_EXT_LATENCY))return &latency;return nullptr;};p.on_main_thread=p.deactivate;return &p;}};
extern "C" CLAP_EXPORT const clap_plugin_entry_t clap_entry={CLAP_VERSION,[](const char*){return true;},[](){},[](const char*id)->const void*{return !strcmp(id,CLAP_PLUGIN_FACTORY_ID)?&factory:nullptr;}};
