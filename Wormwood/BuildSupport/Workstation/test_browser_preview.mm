// Offscreen native regression. Does not launch Mirror or audio devices.
// Optional root/user arguments exercise only the controlled hidden CLAP fixture.
#import <Cocoa/Cocoa.h>
#include "Host/Vst3Host.h"
#include "BrowserPreview.h"
#include "Bridge.h"
#include "json.hpp"
#include <iostream>
#include <stdexcept>
#include <thread>
#include <chrono>
@interface PreviewFixture : NSView
@end
@implementation PreviewFixture
-(void)drawRect:(NSRect)rect {
    [NSColor.redColor setFill];NSRectFill(self.bounds);
    [NSColor.blueColor setFill];NSRectFill(NSMakeRect(10,10,80,40));
}
@end
int main(int argc,char**argv){@autoreleasepool{
    [NSApplication sharedApplication];
    auto* window=Vst3UI_CreateWindow("Offscreen preview regression",800,600);
    auto* content=(__bridge NSView*)Vst3UI_GetContentView(window);
    auto* fixture=[[PreviewFixture alloc]initWithFrame:content.bounds];
    [content addSubview:fixture];
    Vst3UI_SetPreviewMode(true);Vst3UI_ShowWindow(window);
    if(Vst3UI_IsWindowVisible(window))throw std::runtime_error("Preview activated a window");
    const auto png=Vst3UI_CapturePreview(window);Vst3UI_SetPreviewMode(false);
    NSData* data=[[NSData alloc]initWithBase64EncodedString:[NSString stringWithUTF8String:png.c_str()] options:0];
    NSBitmapImageRep* image=[[NSBitmapImageRep alloc]initWithData:data];
    if(!image || image.pixelsWide!=640 || image.pixelsHigh!=480)throw std::runtime_error("Invalid bounded preview image");
    NSColor* color=[[image colorAtX:320 y:240]colorUsingColorSpace:NSColorSpace.deviceRGBColorSpace];
    if(color.redComponent<0.9 || color.blueComponent>0.1)throw std::runtime_error("Preview did not render the view contents");
    if(!Vst3UI_CapturePreview(nullptr).empty())throw std::runtime_error("Missing editor produced an image");
    Vst3UI_CloseWindow(window);
    void* host=ww_plugins_create();
    using Json=nlohmann::json;
    auto command=[&](Json q){return Json::parse(ww_plugins_command(host,q.dump().c_str()));};
    auto before=command({{"op","add"},{"stock","LShaping"},{"track","a"},{"track_kind","audio"}});
    auto invalid=command({{"op","browser_preview"},{"index",999}});
    auto after=command({{"op","status"}});
    if(!invalid.contains("error") || before["inserts"]!=after["inserts"])throw std::runtime_error("Invalid preview changed song inserts");
    if(argc==3){
        auto scanned=command({{"op","scan"},{"root",argv[1]},{"user_root",argv[2]}});
        Json entry;
        for(auto& row:scanned["catalog"])if(row.value("plugin_id","")=="mirror.test.browser-preview")entry=row;
        if(entry.is_null())throw std::runtime_error("Controlled CLAP fixture was not discovered");
        auto pending=command({{"op","browser_preview"},{"index",entry["index"]}});
        if(pending.value("pending",false)!=true)throw std::runtime_error(pending.dump());
        std::this_thread::sleep_for(std::chrono::milliseconds(150));
        auto captured=command({{"op","browser_preview"},{"index",entry["index"]}});
        if(!captured.contains("preview_image"))throw std::runtime_error(captured.dump());
        NSData* bytes=[[NSData alloc]initWithBase64EncodedString:[NSString stringWithUTF8String:captured["preview_image"].get<std::string>().c_str()] options:0];
        NSBitmapImageRep* rep=[[NSBitmapImageRep alloc]initWithData:bytes];
        if(!rep||rep.pixelsWide!=500||rep.pixelsHigh!=200)throw std::runtime_error("CLAP capture was invalid");
        bool bright=false,dark=false;
        for(int y=0;y<200;y+=10)for(int x=0;x<500;x+=10){NSColor* c=[[rep colorAtX:x y:y]colorUsingColorSpace:NSColorSpace.deviceRGBColorSpace];bright|=c.redComponent>.7;dark|=c.redComponent<.2;}
        if(!bright||!dark)throw std::runtime_error("CLAP editor contents were not drawn");
        if(command({{"op","status"}})["inserts"]!=scanned["inserts"])throw std::runtime_error("Successful preview changed song inserts");
        for(NSWindow* w in NSApp.windows)if(w.visible)throw std::runtime_error("Preview showed a native window");
        std::cout<<"Controlled CLAP editor: discovery, warm-up, successful capture, hidden window and song isolation passed.\n";
    }
    ww_plugins_destroy(host);
    std::cout<<"Native preview: hidden window, bounded PNG, drawn pixels, missing editor and insert isolation passed.\n";
}}
