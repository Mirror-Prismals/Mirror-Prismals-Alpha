"""Native VST2 editor window. All calls run on the owning worker thread."""
import ctypes as c
from ctypes import wintypes as w
import time

user = c.WinDLL("user32", use_last_error=True)
kernel = c.WinDLL("kernel32", use_last_error=True)
WindowProc = c.WINFUNCTYPE(c.c_ssize_t, w.HWND, w.UINT, w.WPARAM, w.LPARAM)


class WindowClass(c.Structure):
    _fields_ = [
        ("style", w.UINT), ("procedure", WindowProc), ("class_extra", c.c_int),
        ("window_extra", c.c_int), ("instance", w.HINSTANCE), ("icon", w.HICON),
        ("cursor", w.HANDLE), ("background", w.HBRUSH), ("menu", w.LPCWSTR),
        ("name", w.LPCWSTR),
    ]


class EditorRect(c.Structure):
    _fields_ = [(name, c.c_int16) for name in ("top", "left", "bottom", "right")]


def bind(library, name, result, *args):
    function = getattr(library, name)
    function.restype = result
    function.argtypes = args
    return function


module = bind(kernel, "GetModuleHandleW", w.HMODULE, w.LPCWSTR)
register = bind(user, "RegisterClassW", w.ATOM, c.POINTER(WindowClass))
unregister = bind(user, "UnregisterClassW", w.BOOL, w.LPCWSTR, w.HINSTANCE)
create = bind(user, "CreateWindowExW", w.HWND, w.DWORD, w.LPCWSTR, w.LPCWSTR,
              w.DWORD, c.c_int, c.c_int, c.c_int, c.c_int, w.HWND, w.HMENU,
              w.HINSTANCE, w.LPVOID)
default_proc = bind(user, "DefWindowProcW", c.c_ssize_t, w.HWND, w.UINT, w.WPARAM, w.LPARAM)
destroy = bind(user, "DestroyWindow", w.BOOL, w.HWND)
show = bind(user, "ShowWindow", w.BOOL, w.HWND, c.c_int)
foreground = bind(user, "SetForegroundWindow", w.BOOL, w.HWND)
adjust = bind(user, "AdjustWindowRectEx", w.BOOL, c.POINTER(w.RECT), w.DWORD, w.BOOL, w.DWORD)
position = bind(user, "SetWindowPos", w.BOOL, w.HWND, w.HWND, c.c_int, c.c_int,
                c.c_int, c.c_int, w.UINT)
peek = bind(user, "PeekMessageW", w.BOOL, c.POINTER(w.MSG), w.HWND, w.UINT, w.UINT, w.UINT)
translate = bind(user, "TranslateMessage", w.BOOL, c.POINTER(w.MSG))
dispatch_message = bind(user, "DispatchMessageW", c.c_ssize_t, c.POINTER(w.MSG))

WINDOW_STYLE = 0x00CA0000  # caption, system menu, and minimize button
DEFAULT_POSITION = -2147483648
WM_CLOSE = 0x0010


class Editor:
    def __init__(self, dispatch, title):
        self.dispatch = dispatch
        self.title = title
        self.window = None
        self.opened = False
        self.close_requested = False
        self.requested_size = None
        self.last_idle = 0.0
        self.instance = module(None)
        self.name = "MirrorVst2Editor"
        self.procedure = WindowProc(self.window_proc)
        self.window_class = WindowClass(0, self.procedure, 0, 0, self.instance,
                                        None, None, None, None, self.name)

    def window_proc(self, window, message, wparam, lparam):
        if message == WM_CLOSE:
            self.close_requested = True
            return 0
        return default_proc(window, message, wparam, lparam)

    def open(self):
        if self.window:
            return
        if not register(c.byref(self.window_class)):
            raise c.WinError(c.get_last_error())
        self.window = create(0, self.name, self.title, WINDOW_STYLE, DEFAULT_POSITION,
                             DEFAULT_POSITION, 640, 480, None, None, self.instance, None)
        if not self.window:
            error = c.WinError(c.get_last_error())
            unregister(self.name, self.instance)
            raise error
        try:
            self.dispatch(14, pointer=self.window)  # effEditOpen
            self.opened = True
            rect = c.POINTER(EditorRect)()
            self.dispatch(13, pointer=c.byref(rect))  # effEditGetRect
            if self.requested_size:
                self.resize(*self.requested_size)
                self.requested_size = None
            elif rect:
                self.resize(rect.contents.right - rect.contents.left,
                            rect.contents.bottom - rect.contents.top)
            show(self.window, 5)
            # The first ShowWindow can inherit a hidden worker startup state.
            position(self.window, None, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0004 | 0x0040)
            foreground(self.window)
        except Exception:
            self.close()
            raise

    def resize(self, width, height):
        if not 1 <= width <= 8192 or not 1 <= height <= 8192:
            return
        rect = w.RECT(0, 0, width, height)
        if adjust(c.byref(rect), WINDOW_STYLE, False, 0):
            position(self.window, None, 0, 0, rect.right - rect.left,
                     rect.bottom - rect.top, 0x0002 | 0x0004 | 0x0010)

    def pump(self):
        message = w.MSG()
        for _ in range(128):
            if not peek(c.byref(message), None, 0, 0, 1):
                break
            translate(c.byref(message))
            dispatch_message(c.byref(message))
        if self.close_requested:
            self.close()
        elif self.window:
            if self.requested_size:
                self.resize(*self.requested_size)
                self.requested_size = None
            now = time.monotonic()
            if now - self.last_idle >= 0.015:
                self.last_idle = now
                self.dispatch(19)  # effEditIdle

    def close(self):
        if not self.window:
            return
        try:
            if self.opened:
                self.dispatch(15)  # effEditClose
        finally:
            destroy(self.window)
            unregister(self.name, self.instance)
            self.window = None
            self.opened = False
            self.close_requested = False
            self.requested_size = None
