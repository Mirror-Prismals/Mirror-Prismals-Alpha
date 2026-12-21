// Run with test_stock_keyboard.py. Send events only to this test's own
// AppKit windows. Keep the real GLFW focus/release path, including key up.
#import <Cocoa/Cocoa.h>
#define GLFW_INCLUDE_NONE
#define GLFW_EXPOSE_NATIVE_COCOA
#include <GLFW/glfw3.h>
#include <GLFW/glfw3native.h>
#include <dlfcn.h>
#include <stdexcept>
#include <cstring>
#include "MirrorStock.h"

static bool playing;
static int losses;
static bool inputOn() { return playing; }
static void require(bool ok, const char *what) {
    if (!ok) {
        NSLog(@"FAIL: %s (active %d, main %@, key %@)",what,NSApp.active,NSApp.mainWindow,NSApp.keyWindow);
        exit(1);
    }
}
static void pump(double seconds = 0.06) {
    const double end = glfwGetTime() + seconds;
    int cycles = 0;
    do { @autoreleasepool { glfwPollEvents(); [NSThread sleepForTimeInterval:0.002]; } }
    while (++cycles < 5 || glfwGetTime() < end);
}
static void key(NSString *name, unsigned short code, bool down) {
    NSWindow *window = NSApp.keyWindow;
    require(window != nil, "no key window");
    [NSApp sendEvent:[NSEvent keyEventWithType:down ? NSEventTypeKeyDown : NSEventTypeKeyUp
        location:NSZeroPoint modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime
        windowNumber:window.windowNumber context:nil characters:name
        charactersIgnoringModifiers:name isARepeat:NO keyCode:code]];
}
static void expectKey(NSWindow *window, const char *what) {
    // Wait for the editor to render the field and deliver the queued request.
    const double limit = glfwGetTime() + 1.5;
    while (!window.keyWindow && glfwGetTime() < limit) pump(.02);
    require(window.keyWindow,what);
}
static void mouse(NSView *view, NSEventType type, CGFloat x, CGFloat y) {
    NSPoint local = NSMakePoint(x, view.flipped ? y : view.bounds.size.height-y);
    NSPoint point = [view convertPoint:local toView:nil];
    NSEvent *event = [NSEvent mouseEventWithType:type location:point modifierFlags:0
        timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:view.window.windowNumber
        context:nil eventNumber:1 clickCount:1 pressure:1];
    // Local NSEvents never move the system cursor. Deliver the tracking
    // area's position update to the actual hit view before pressing. The
    // editor uses its last tracked point, not the location in mouseDown.
    // Keep down, drag and up on the normal window activation path.
    if (type == NSEventTypeMouseMoved || type == NSEventTypeLeftMouseDown) {
        NSView *target = [view hitTest:local];
        require(target != nil, "editor point in view");
        [target mouseMoved:[NSEvent mouseEventWithType:NSEventTypeMouseMoved location:point
            modifierFlags:0 timestamp:event.timestamp windowNumber:view.window.windowNumber
            context:nil eventNumber:0 clickCount:0 pressure:0]];
    }
    if (type != NSEventTypeMouseMoved) [NSApp sendEvent:event];
    pump(.09);
}
static void click(NSView *view, CGFloat x, CGFloat y) {
    mouse(view,NSEventTypeMouseMoved,x,y);
    mouse(view,NSEventTypeLeftMouseDown,x,y);
    mouse(view,NSEventTypeLeftMouseUp,x,y);
}

// The optional real-module check uses the published mirror_stock_v1 layout.
// No headers, editor implementation or DSP from In the Box are linked here.
struct Slice { const void *data; size_t len; };
struct Buffer { void *data; size_t len, capacity; };
struct Api {
    uint32_t version;
    void* (*create)(Slice,uint32_t);
    void (*destroy)(void*);
    void (*reset)(void*);
    size_t (*latency)(void*);
    bool (*set)(void*,uint32_t,double);
    bool (*process)(void*,float(*)[2],size_t,const float*);
    bool (*control)(void*,uint32_t,Slice,Buffer*);
    void (*release)(Buffer);
};
static const Api *api;
static Buffer control(void *device, unsigned op, Slice input = {}) {
    Buffer b{};
    require(api->control(device,op,input,&b),"stock editor command");
    return b;
}
static nlohmann::json parameters(void *device) {
    auto saved = control(device,1);
    const char *data = static_cast<const char*>(saved.data);
    auto values = nlohmann::json::parse(data,data+saved.len).at(0);
    api->release(saved);
    return values;
}
static void run(GLFWwindow *daw, const char *id, bool legacy) {
    NSWindow *owner = glfwGetCocoaWindow(daw);
    fprintf(stderr,"checking %s\n",id);
    playing = true;
    unsigned size[] = {360,220};
    void *device = nullptr;
    if (api) {
        device = api->create({id,strlen(id)},48000);
        require(device,"create stock device");
        auto dimensions = control(device,5);
        require(dimensions.len==sizeof(size),"editor size");
        memcpy(size,dimensions.data,sizeof(size));
        api->release(dimensions);
    }
    losses = 0;
    key(@"a",0,true);
    require(glfwGetKey(daw,GLFW_KEY_A)==GLFW_PRESS,"held A before editor");
    auto *editor = MirrorStock_CreateWindow(id,size[0],size[1],inputOn);
    void *parent = Vst3UI_GetContentView(editor);
    NSView *view = (__bridge NSView*)parent;
    NSWindow *panel = view.window;
    if (api) api->release(control(device,6,{&parent,sizeof(parent)}));
    Vst3UI_ShowWindow(editor);
    // The first Metal frame may take longer than the nominal interval.
    // Dispatch fresh events after the initial pipeline creation finishes.
    pump(api ? .8 : .08);
    pump(.2);
    require(owner.keyWindow && panel.visible && !panel.canBecomeKeyWindow,"open keeps DAW key");
    // Color Distortion is the first module in a fresh rack. Exercise its
    // Feedback knob, and prove the gesture reached the DSP parameters.
    auto before = api ? parameters(device) : nlohmann::json();
    mouse(view,NSEventTypeMouseMoved,165,193);
    mouse(view,NSEventTypeLeftMouseDown,165,193);
    mouse(view,NSEventTypeLeftMouseDragged,165,181);
    mouse(view,NSEventTypeLeftMouseDragged,165,164);
    require(owner.keyWindow && !losses && glfwGetKey(daw,GLFW_KEY_A)==GLFW_PRESS,"hold during drag");
    key(@"s",1,true);
    require(glfwGetKey(daw,GLFW_KEY_S)==GLFW_PRESS,"second note during drag");
    key(@"a",0,false);
    mouse(view,NSEventTypeLeftMouseUp,165,164);
    require(!losses && glfwGetKey(daw,GLFW_KEY_A)==GLFW_RELEASE &&
        glfwGetKey(daw,GLFW_KEY_S)==GLFW_PRESS,"separate releases across drag");
    key(@"s",1,false);
    require(glfwGetKey(daw,GLFW_KEY_S)==GLFW_RELEASE,"release after drag");
    if (api) {
        const auto after = parameters(device);
        require(before.at("u1_engine_feedback_1") != after.at("u1_engine_feedback_1"),
                "real plug-in knob moved");
    }
    Vst3UI_HideWindow(editor);
    Vst3UI_ShowWindow(editor);
    pump();
    require(owner.keyWindow && !losses,"hide/reopen retains keyboard");
    playing = false;
    require(panel.canBecomeKeyWindow == legacy,"legacy Input Off or field-aware editor");
    playing = true;
    if (api && !legacy) {
        // The default rack with an isolated, empty preset library.
        click(view,349,26);
        pump(.15);
        click(view,465,view.bounds.size.height*.5+22);
        expectKey(panel,"rack name takes typing focus");
        key(@"a",0,true);
        require(glfwGetKey(daw,GLFW_KEY_A)==GLFW_RELEASE,"typing must not play notes");
        key(@"a",0,false);
        key(@"\r",36,true);
        key(@"\r",36,false);
        expectKey(owner,"return to DAW after typing");
        key(@"a",0,true);
        require(glfwGetKey(daw,GLFW_KEY_A)==GLFW_PRESS,"play again after Return");
        key(@"a",0,false);
        click(view,465,view.bounds.size.height*.5+22);
        expectKey(panel,"type again");
        click(view,165,193);
        expectKey(owner,"clicking a knob ends typing");
        click(view,465,view.bounds.size.height*.5+22);
        expectKey(panel,"type before closing");
        Vst3UI_HideWindow(editor);
        pump();
        require(owner.keyWindow,"hiding a typing editor returns the keyboard");
        Vst3UI_ShowWindow(editor);
        pump(.12);
        require(owner.keyWindow,"a retained field cannot take focus on reopen");
    }
    if (api) api->release(control(device,7));
    Vst3UI_CloseWindow(editor);
    if (api) api->destroy(device);
    pump();
    require(owner.keyWindow,"owner after close");
    printf("%s passed\n",id);
}
int main(int argc, char **argv) { @autoreleasepool {
    require(glfwInit(),"glfw init");
    glfwWindowHint(GLFW_CLIENT_API,GLFW_NO_API);
    auto *daw = glfwCreateWindow(480,270,"Mirror keyboard check",nullptr,nullptr);
    require(daw,"DAW window");
    glfwSetWindowFocusCallback(daw,[](GLFWwindow*,int focused){ if (!focused) ++losses; });
    [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
    [NSApp activateIgnoringOtherApps:YES];
    [glfwGetCocoaWindow(daw) makeKeyAndOrderFront:nil];
    pump(.55);
    if (argc>1) {
        void *lib=dlopen(argv[1],RTLD_NOW|RTLD_LOCAL);
        if (!lib) { fprintf(stderr,"%s\n",dlerror());return 1; }
        auto get = (const Api*(*)())dlsym(lib,"mirror_stock_v1");
        require(get && (api=get())->version==1,"stock ABI");
    }
    bool legacy = !api || (argc>2 && !strcmp(argv[2],"--legacy"));
    run(daw,"in-the-box",legacy);
    run(daw,"in-the-box-midi",legacy);
    key(@"a",0,true);
    auto *third = Vst3UI_CreateWindow("Other format",300,220);
    Vst3UI_ShowWindow(third);
    pump();
    require(!glfwGetWindowAttrib(daw,GLFW_FOCUSED),"other formats keep ordinary window behavior");
    require(glfwGetKey(daw,GLFW_KEY_A)==GLFW_RELEASE,"real focus loss still clears held notes");
    Vst3UI_CloseWindow(third);
    glfwDestroyWindow(daw);
    glfwTerminate();
    return 0;
}}
