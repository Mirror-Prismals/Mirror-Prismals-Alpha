//! i386 QuickDraw pixel buffers and offscreen Quartz rendering for legacy editors.
//! Guest context, image, and provider values are opaque tokens. Display objects
//! and image memory belong to this worker and never address the host from a guest.

use super::{
    cf32::ResourceImage,
    guest::{GateCall, GateValue, Guest, GuestCallback, PAGE_SIZE, READ, WRITE},
    macho::Architecture,
};
use std::{
    collections::BTreeMap,
    ffi::{CString, c_char, c_int, c_ulong, c_void},
    ops::Range,
    ptr::{self, NonNull},
    rc::Rc,
};

const MAX_DIMENSION: usize = 4096;
const MAX_PIXELS: usize = 4 * 1024 * 1024;
const MAX_WORLD_BYTES: usize = MAX_PIXELS * 4;
pub(super) const PIXEL_ARENA_BYTES: usize = MAX_WORLD_BYTES + 4 * PAGE_SIZE;
const MAX_PROVIDER_BYTES: usize = 16 * 1024 * 1024;
const TOTAL_PROVIDER_BYTES: usize = 32 * 1024 * 1024;
const TOTAL_IMAGE_PIXELS: usize = 16 * 1024 * 1024;
const MAX_SURFACES: usize = 4;
const MAX_OBJECTS: usize = 256;
const MAX_STATE_DEPTH: usize = 128;
const MAX_PNG_BYTES: usize = 1024 * 1024;
const STRIDE: u64 = 16;
const BITMAP_RGBA: u32 = 0x4001;
const BITMAP_XRGB: u32 = 0x4006;
const PARAM_ERR: u64 = (-50i32) as u32 as u64;

#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[repr(C)]
struct Transform {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGContextSaveGState(context: *const c_void);
    fn CGContextRestoreGState(context: *const c_void);
    fn CGContextBeginPath(context: *const c_void);
    fn CGContextClosePath(context: *const c_void);
    fn CGContextSynchronize(context: *const c_void);
    fn CGContextTranslateCTM(context: *const c_void, x: f64, y: f64);
    fn CGContextScaleCTM(context: *const c_void, x: f64, y: f64);
    fn CGContextRotateCTM(context: *const c_void, angle: f64);
    fn CGContextSetAlpha(context: *const c_void, alpha: f64);
    fn CGContextSetLineWidth(context: *const c_void, width: f64);
    fn CGContextSetRGBFillColor(context: *const c_void, r: f64, g: f64, b: f64, a: f64);
    fn CGContextSetRGBStrokeColor(context: *const c_void, r: f64, g: f64, b: f64, a: f64);
    fn CGContextMoveToPoint(context: *const c_void, x: f64, y: f64);
    fn CGContextAddLineToPoint(context: *const c_void, x: f64, y: f64);
    fn CGContextSetTextPosition(context: *const c_void, x: f64, y: f64);
    fn CGContextGetTextPosition(context: *const c_void) -> Point;
    fn CGContextClipToRect(context: *const c_void, rect: Rect);
    fn CGContextClearRect(context: *const c_void, rect: Rect);
    fn CGContextFillRect(context: *const c_void, rect: Rect);
    fn CGContextDrawImage(context: *const c_void, rect: Rect, image: *const c_void);
    fn CGContextSetShouldAntialias(context: *const c_void, enabled: bool);
    fn CGContextDrawPath(context: *const c_void, mode: c_int);
    fn CGContextSetTextDrawingMode(context: *const c_void, mode: c_int);
    fn CGContextSetFillColorSpace(context: *const c_void, space: *const c_void);
    fn CGContextSetStrokeColorSpace(context: *const c_void, space: *const c_void);
    fn CGContextSelectFont(context: *const c_void, name: *const c_char, size: f64, encoding: c_int);
    fn CGContextShowText(context: *const c_void, text: *const c_char, length: usize);
    fn CGContextSetTextMatrix(context: *const c_void, transform: Transform);
    fn CGContextSetLineDash(context: *const c_void, phase: f64, lengths: *const f64, count: usize);
    fn CGContextRelease(context: *const c_void);
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits: usize,
        stride: usize,
        space: *const c_void,
        flags: u32,
    ) -> *mut c_void;
    fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
    fn CGColorSpaceRelease(space: *const c_void);
    fn CGImageCreate(
        width: usize,
        height: usize,
        bits: usize,
        pixel_bits: usize,
        stride: usize,
        color: *const c_void,
        flags: u32,
        provider: *const c_void,
        decode: *const f64,
        interpolate: bool,
        intent: c_int,
    ) -> *mut c_void;
    fn CGImageGetWidth(image: *const c_void) -> usize;
    fn CGImageGetHeight(image: *const c_void) -> usize;
    fn CGImageRelease(image: *const c_void);
    fn CGDataProviderCreateWithData(
        info: *mut c_void,
        data: *const c_void,
        size: usize,
        release_data: Option<unsafe extern "C" fn(*mut c_void, *const c_void, usize)>,
    ) -> *mut c_void;
    fn CGDataProviderRelease(provider: *const c_void);
}

#[link(name = "z")]
unsafe extern "C" {
    fn compressBound(source_len: c_ulong) -> c_ulong;
    fn compress2(
        dest: *mut u8,
        dest_len: *mut c_ulong,
        source: *const u8,
        source_len: c_ulong,
        level: c_int,
    ) -> c_int;
    fn crc32(crc: c_ulong, buf: *const u8, len: u32) -> c_ulong;
}

#[derive(Clone, Copy)]
pub(super) enum CanvasCall {
    Save,
    Restore,
    BeginPath,
    ClosePath,
    Synchronize,
    Translate,
    Scale,
    Rotate,
    Alpha,
    LineWidth,
    FillColor,
    StrokeColor,
    Move,
    Line,
    TextPosition,
    GetTextPosition,
    Clip,
    Clear,
    Fill,
    DrawImage,
    Antialias,
    DrawPath,
    TextMode,
    FillSpace,
    StrokeSpace,
    Font,
    Text,
    TextMatrix,
    LineDash,
    CreateColorSpace,
    ReleaseColorSpace,
    CreateImage,
    ImageWidth,
    ImageHeight,
    RetainImage,
    ReleaseImage,
    CreateProvider,
    CreateProviderWithData,
    ReleaseProvider,
    NewWorld,
    DisposeWorld,
    WorldPixMap,
    PixBase,
    PixBounds,
    PixDepth,
    PixRowBytes,
    LockPixels,
    UnlockPixels,
}

impl CanvasCall {
    pub(super) fn from_symbol(name: &str, arch: Architecture) -> Option<Self> {
        if arch != Architecture::I386 {
            return None;
        }
        Some(match name {
            "_CGContextSaveGState" => Self::Save,
            "_CGContextRestoreGState" => Self::Restore,
            "_CGContextBeginPath" => Self::BeginPath,
            "_CGContextClosePath" => Self::ClosePath,
            "_CGContextSynchronize" => Self::Synchronize,
            "_CGContextTranslateCTM" => Self::Translate,
            "_CGContextScaleCTM" => Self::Scale,
            "_CGContextRotateCTM" => Self::Rotate,
            "_CGContextSetAlpha" => Self::Alpha,
            "_CGContextSetLineWidth" => Self::LineWidth,
            "_CGContextSetRGBFillColor" => Self::FillColor,
            "_CGContextSetRGBStrokeColor" => Self::StrokeColor,
            "_CGContextMoveToPoint" => Self::Move,
            "_CGContextAddLineToPoint" => Self::Line,
            "_CGContextSetTextPosition" => Self::TextPosition,
            "_CGContextGetTextPosition" => Self::GetTextPosition,
            "_CGContextClipToRect" => Self::Clip,
            "_CGContextClearRect" => Self::Clear,
            "_CGContextFillRect" => Self::Fill,
            "_CGContextDrawImage" => Self::DrawImage,
            "_CGContextSetShouldAntialias" => Self::Antialias,
            "_CGContextDrawPath" => Self::DrawPath,
            "_CGContextSetTextDrawingMode" => Self::TextMode,
            "_CGContextSetFillColorSpace" => Self::FillSpace,
            "_CGContextSetStrokeColorSpace" => Self::StrokeSpace,
            "_CGContextSelectFont" => Self::Font,
            "_CGContextShowText" => Self::Text,
            "_CGContextSetTextMatrix" => Self::TextMatrix,
            "_CGContextSetLineDash" => Self::LineDash,
            "_CGColorSpaceCreateDeviceRGB" => Self::CreateColorSpace,
            "_CGColorSpaceRelease" => Self::ReleaseColorSpace,
            "_CGImageCreate" => Self::CreateImage,
            "_CGImageGetWidth" => Self::ImageWidth,
            "_CGImageGetHeight" => Self::ImageHeight,
            "_CGImageRetain" => Self::RetainImage,
            "_CGImageRelease" => Self::ReleaseImage,
            "_CGDataProviderCreate" => Self::CreateProvider,
            "_CGDataProviderCreateWithData" => Self::CreateProviderWithData,
            "_CGDataProviderRelease" => Self::ReleaseProvider,
            "_NewGWorld" => Self::NewWorld,
            "_DisposeGWorld" => Self::DisposeWorld,
            "_GetGWorldPixMap" => Self::WorldPixMap,
            "_GetPixBaseAddr" => Self::PixBase,
            "_GetPixBounds" => Self::PixBounds,
            "_GetPixDepth" => Self::PixDepth,
            "_GetPixRowBytes" => Self::PixRowBytes,
            "_LockPixels" => Self::LockPixels,
            "_UnlockPixels" => Self::UnlockPixels,
            _ => return None,
        })
    }
}

struct Surface {
    context: NonNull<c_void>,
    pixels: Box<[u8]>,
    width: usize,
    height: usize,
    depth: usize,
    quickdraw_depth: Option<usize>,
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe { CGContextRelease(self.context.as_ptr()) };
    }
}

struct ColorSpace(NonNull<c_void>);

impl ColorSpace {
    fn new() -> Result<Self, String> {
        NonNull::new(unsafe { CGColorSpaceCreateDeviceRGB() })
            .map(Self)
            .ok_or_else(|| "Could not create i386 device RGB color space".into())
    }
}

impl Drop for ColorSpace {
    fn drop(&mut self) {
        unsafe { CGColorSpaceRelease(self.0.as_ptr()) };
    }
}

enum ImageBacking {
    Native(NonNull<c_void>),
    Resource(Rc<ResourceImage>),
}

struct Image {
    backing: ImageBacking,
    width: usize,
    height: usize,
    refs: u32,
    provider: Option<u64>,
}

impl Image {
    fn ptr(&self) -> *const c_void {
        match &self.backing {
            ImageBacking::Native(pointer) => pointer.as_ptr(),
            ImageBacking::Resource(image) => image.ptr(),
        }
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        if let ImageBacking::Native(pointer) = self.backing {
            unsafe { CGImageRelease(pointer.as_ptr()) };
        }
    }
}

struct ProviderData {
    native: NonNull<c_void>,
    bytes: Box<[u8]>,
}

impl ProviderData {
    fn new(bytes: Box<[u8]>) -> Option<Self> {
        let native = unsafe {
            CGDataProviderCreateWithData(ptr::null_mut(), bytes.as_ptr().cast(), bytes.len(), None)
        };
        Some(Self {
            native: NonNull::new(native)?,
            bytes,
        })
    }
}

impl Drop for ProviderData {
    fn drop(&mut self) {
        unsafe { CGDataProviderRelease(self.native.as_ptr()) };
    }
}

#[derive(Clone, Copy)]
struct ProviderCallbacks {
    info: u64,
    read: u64,
    rewind: u64,
    release: u64,
}

struct Provider {
    data: Option<ProviderData>,
    callbacks: Option<ProviderCallbacks>,
    refs: u32,
}

struct World {
    allocation: Range<u64>,
    handle: u64,
    bounds: [u8; 8],
    width: usize,
    height: usize,
    locked: bool,
}

struct PendingProvider {
    token: u64,
    allocation: Range<u64>,
    needed: usize,
    reading: bool,
}

pub(super) struct Canvas32 {
    tokens: Range<u64>,
    free: BTreeMap<u64, u64>,
    surfaces: BTreeMap<u64, Surface>,
    colors: BTreeMap<u64, ColorSpace>,
    images: BTreeMap<u64, Image>,
    providers: BTreeMap<u64, Provider>,
    worlds: BTreeMap<u64, World>,
    pixmaps: BTreeMap<u64, u64>,
    pending: Option<PendingProvider>,
}

impl Canvas32 {
    /// The caller reserves both ranges for this worker. Only the pixel range is
    /// mapped. The tokens never point to host objects or guest memory.
    pub(super) fn new(
        guest: &mut Guest,
        tokens: Range<u64>,
        pixels: Range<u64>,
    ) -> Result<Self, String> {
        let bytes = pixels
            .end
            .checked_sub(pixels.start)
            .ok_or("Invalid i386 canvas pixel range")?;
        if tokens.start == 0
            || tokens.is_empty()
            || tokens.end > 1 << 32
            || !tokens.start.is_multiple_of(STRIDE)
            || !tokens.end.is_multiple_of(STRIDE)
            || bytes != PIXEL_ARENA_BYTES as u64
            || pixels.end > 1 << 32
            || (tokens.start < pixels.end && pixels.start < tokens.end)
        {
            return Err("Invalid i386 canvas memory reservation".into());
        }
        guest.map(pixels.start, bytes as usize, READ | WRITE)?;
        Ok(Self {
            tokens,
            free: BTreeMap::from([(pixels.start, bytes)]),
            surfaces: BTreeMap::new(),
            colors: BTreeMap::new(),
            images: BTreeMap::new(),
            providers: BTreeMap::new(),
            worlds: BTreeMap::new(),
            pixmaps: BTreeMap::new(),
            pending: None,
        })
    }

    fn token(&mut self) -> Result<u64, String> {
        let token = self.tokens.start;
        self.tokens.start = token
            .checked_add(STRIDE)
            .filter(|&end| end <= self.tokens.end)
            .ok_or("i386 canvas token range exhausted")?;
        Ok(token)
    }

    fn reserve(&mut self, size: usize) -> Result<Range<u64>, String> {
        let size = (size as u64).next_multiple_of(STRIDE);
        let (start, available) = self
            .free
            .iter()
            .find_map(|(&start, &available)| {
                (available >= size && size != 0).then_some((start, available))
            })
            .ok_or("i386 canvas pixel memory exhausted")?;
        self.free.remove(&start);
        let end = start + size;
        if size < available {
            self.free.insert(end, available - size);
        }
        Ok(start..end)
    }

    fn reclaim(&mut self, mut allocation: Range<u64>) {
        if let Some((&address, &size)) = self.free.range(..allocation.start).next_back()
            && address + size == allocation.start
        {
            self.free.remove(&address);
            allocation.start = address;
        }
        if let Some(size) = self.free.remove(&allocation.end) {
            allocation.end += size;
        }
        self.free
            .insert(allocation.start, allocation.end - allocation.start);
    }

    pub(super) fn create_surface(&mut self, width: usize, height: usize) -> Result<u64, String> {
        let size = pixel_bytes(width, height)?;
        if self.surfaces.len() >= MAX_SURFACES {
            return Err("Too many live i386 editor surfaces".into());
        }
        let token = self.token()?;
        let mut pixels = vec![0; size].into_boxed_slice();
        let context = bitmap_context(&mut pixels, width, height, BITMAP_RGBA)?;
        unsafe {
            CGContextTranslateCTM(context.as_ptr(), 0.0, height as f64);
            CGContextScaleCTM(context.as_ptr(), 1.0, -1.0);
        }
        self.surfaces.insert(
            token,
            Surface {
                context,
                pixels,
                width,
                height,
                depth: 0,
                quickdraw_depth: None,
            },
        );
        Ok(token)
    }

    pub(super) fn remove_surface(&mut self, token: u64) -> Result<(), String> {
        self.surfaces
            .remove(&token)
            .ok_or("Unknown i386 drawing context")?;
        Ok(())
    }

    pub(super) fn dimensions(&self, token: u64) -> Result<(usize, usize), String> {
        self.surfaces
            .get(&token)
            .map(|surface| (surface.width, surface.height))
            .ok_or_else(|| "Unknown i386 drawing context".into())
    }

    pub(super) fn begin_quickdraw(&mut self, token: u64) -> Result<(), String> {
        let surface = self
            .surfaces
            .get_mut(&token)
            .ok_or("Unknown i386 drawing context")?;
        if surface.quickdraw_depth.is_some() {
            return Err("Nested i386 QuickDraw drawing context".into());
        }
        surface.quickdraw_depth = Some(surface.depth);
        unsafe {
            CGContextSaveGState(surface.context.as_ptr());
            CGContextScaleCTM(surface.context.as_ptr(), 1.0, -1.0);
            CGContextTranslateCTM(surface.context.as_ptr(), 0.0, -(surface.height as f64));
        }
        Ok(())
    }

    pub(super) fn end_quickdraw(&mut self, token: u64) -> Result<(), String> {
        let surface = self
            .surfaces
            .get_mut(&token)
            .ok_or("Unknown i386 drawing context")?;
        if surface.quickdraw_depth != Some(surface.depth) {
            return Err("Unbalanced i386 QuickDraw drawing context".into());
        }
        unsafe { CGContextRestoreGState(surface.context.as_ptr()) };
        surface.quickdraw_depth = None;
        Ok(())
    }

    pub(super) fn snapshot_png(&self, token: u64) -> Result<Vec<u8>, String> {
        let surface = self
            .surfaces
            .get(&token)
            .ok_or("Unknown i386 drawing context")?;
        if surface.depth != 0 || surface.quickdraw_depth.is_some() {
            return Err("i386 editor frame has an unbalanced drawing context".into());
        }
        unsafe { CGContextSynchronize(surface.context.as_ptr()) };
        encode_png(surface.width, surface.height, &surface.pixels)
    }

    pub(super) fn has_world(&self, token: u64) -> bool {
        self.worlds.contains_key(&token)
    }

    fn new_world(&mut self, guest: &mut Guest, args: [u64; 6]) -> Result<u64, String> {
        let [output, depth, address, table, device, flags] = args;
        if !matches!(depth, 0 | 32) || table != 0 || device != 0 || flags != 0 {
            return Err("Unsupported i386 QuickDraw pixel format/options".into());
        }
        let mut bounds = [0; 8];
        guest.read(address, &mut bounds)?;
        let coord = |offset| i32::from(i16::from_le_bytes([bounds[offset], bounds[offset + 1]]));
        let (width, height) = (coord(6) - coord(2), coord(4) - coord(0));
        if !(1..=4095).contains(&width) || !(1..=4096).contains(&height) {
            return Ok(PARAM_ERR);
        }
        let (width, height) = (width as usize, height as usize);
        let Ok(size) = pixel_bytes(width, height) else {
            return Ok(PARAM_ERR);
        };
        if self.worlds.len() >= MAX_OBJECTS {
            return Err("Too many i386 QuickDraw worlds".into());
        }
        let token = self.token()?;
        let allocation = self.reserve(size + 56)?;
        let pixmap = allocation.start + size as u64;
        let handle = pixmap + 52;
        let mut record = [0; 50];
        record[..4].copy_from_slice(&(allocation.start as u32).to_le_bytes());
        record[4..6].copy_from_slice(&((width as u16 * 4) | 0x8000).to_le_bytes());
        record[6..14].copy_from_slice(&bounds);
        record[22..26].copy_from_slice(&(72u32 << 16).to_le_bytes());
        record[26..30].copy_from_slice(&(72u32 << 16).to_le_bytes());
        record[30..38].copy_from_slice(&[16, 0, 32, 0, 3, 0, 8, 0]);
        let write = guest
            .write(allocation.start, &vec![0; size])
            .and_then(|()| guest.write(pixmap, &record))
            .and_then(|()| guest.write(handle, &(pixmap as u32).to_le_bytes()))
            .and_then(|()| guest.write(output, &(token as u32).to_le_bytes()));
        if let Err(error) = write {
            self.reclaim(allocation);
            return Err(error);
        }
        self.pixmaps.insert(handle, token);
        self.worlds.insert(
            token,
            World {
                allocation,
                handle,
                bounds,
                width,
                height,
                locked: false,
            },
        );
        Ok(0)
    }

    pub(super) fn draw_world(
        &self,
        guest: &mut Guest,
        world: u64,
        image: u64,
    ) -> Result<(), String> {
        let image = self
            .images
            .get(&image)
            .ok_or("Unknown i386 drawing image")?;
        self.draw_into_world(guest, world, image.ptr())
    }

    pub(super) fn draw_resource_world(
        &self,
        guest: &mut Guest,
        world: u64,
        image: &ResourceImage,
    ) -> Result<(), String> {
        self.draw_into_world(guest, world, image.ptr())
    }

    fn draw_into_world(
        &self,
        guest: &mut Guest,
        world: u64,
        image: *const c_void,
    ) -> Result<(), String> {
        let world = self
            .worlds
            .get(&world)
            .ok_or("Unknown i386 QuickDraw world")?;
        let mut pixels = vec![0; world.width * world.height * 4];
        guest.read(world.allocation.start, &mut pixels)?;
        let context = bitmap_context(&mut pixels, world.width, world.height, BITMAP_XRGB)?;
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            width: world.width as f64,
            height: world.height as f64,
        };
        // XRGB PixMap storage already yields top-to-bottom rows.
        unsafe {
            CGContextDrawImage(context.as_ptr(), rect, image);
            CGContextRelease(context.as_ptr());
        }
        guest.write(world.allocation.start, &pixels)
    }

    fn check_image_budget(&self, width: usize, height: usize) -> Result<(), String> {
        pixel_bytes(width, height)?;
        let live_pixels = self
            .images
            .values()
            .map(|image| image.width * image.height)
            .sum::<usize>();
        if self.images.len() >= MAX_OBJECTS || live_pixels + width * height > TOTAL_IMAGE_PIXELS {
            return Err("i386 image pixel budget exceeded".into());
        }
        Ok(())
    }

    pub(super) fn add_resource_image(&mut self, image: Rc<ResourceImage>) -> Result<u64, String> {
        let (width, height) = image.size();
        self.check_image_budget(width, height)?;
        let token = self.token()?;
        self.images.insert(
            token,
            Image {
                backing: ImageBacking::Resource(image),
                width,
                height,
                refs: 1,
                provider: None,
            },
        );
        Ok(token)
    }

    pub(super) fn image_dimensions(&self, token: u64) -> Result<(usize, usize), String> {
        self.images
            .get(&token)
            .map(|image| (image.width, image.height))
            .ok_or_else(|| "Unknown i386 image token".into())
    }

    pub(super) fn retain_image(&mut self, token: u64) -> Result<u64, String> {
        let image = self
            .images
            .get_mut(&token)
            .ok_or("Unknown i386 image token")?;
        image.refs = image
            .refs
            .checked_add(1)
            .ok_or("i386 image reference limit exceeded")?;
        Ok(token)
    }

    pub(super) fn release_image(&mut self, token: u64) -> Result<GateValue, String> {
        let image = self
            .images
            .get_mut(&token)
            .ok_or("Unknown i386 image token")?;
        image.refs -= 1;
        if image.refs == 0 {
            let provider = image.provider;
            self.images.remove(&token);
            if let Some(provider) = provider {
                return self.release_provider(provider);
            }
        }
        Ok(GateValue::Integer(0))
    }

    fn remaining_provider_bytes(&self) -> usize {
        TOTAL_PROVIDER_BYTES
            - self
                .providers
                .values()
                .filter_map(|provider| provider.data.as_ref())
                .map(|data| data.bytes.len())
                .sum::<usize>()
    }

    fn insert_provider(&mut self, provider: Provider) -> Result<u64, String> {
        if self.providers.len() >= MAX_OBJECTS {
            return Err("Too many i386 data providers".into());
        }
        let token = self.token()?;
        self.providers.insert(token, provider);
        Ok(token)
    }

    fn release_provider(&mut self, token: u64) -> Result<GateValue, String> {
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.token == token)
        {
            return Err("Cannot release an i386 provider during its read callback".into());
        }
        let provider = self
            .providers
            .get_mut(&token)
            .ok_or("Unknown i386 data provider")?;
        provider.refs -= 1;
        if provider.refs == 0 {
            let callbacks = provider.callbacks;
            self.providers.remove(&token);
            if let Some(callbacks) = callbacks.filter(|callbacks| callbacks.release != 0) {
                return Ok(GateValue::CallBatch(vec![GuestCallback {
                    address: callbacks.release,
                    argument: Some(callbacks.info),
                }]));
            }
        }
        Ok(GateValue::Integer(0))
    }

    fn sequential_read(
        &mut self,
        guest: &Guest,
        provider: u64,
        size: usize,
        result: Option<u64>,
    ) -> Result<Option<GateValue>, String> {
        let source = self
            .providers
            .get(&provider)
            .ok_or("Unknown i386 data provider")?;
        if source.data.is_some() {
            return Ok(None);
        }
        let callbacks = source
            .callbacks
            .ok_or("Missing i386 sequential provider callbacks")?;
        if let Some(result) = result {
            let pending = self
                .pending
                .take()
                .ok_or("Missing i386 data provider continuation")?;
            if pending.token != provider || pending.needed != size {
                self.reclaim(pending.allocation);
                return Err("Mismatched i386 data provider continuation".into());
            }
            if !pending.reading {
                return Ok(Some(self.read_provider(callbacks, pending)));
            }
            let mut bytes = vec![0; size].into_boxed_slice();
            let read = if result == size as u64 {
                guest.read(pending.allocation.start, &mut bytes)
            } else {
                Err("i386 sequential image provider returned a short read".into())
            };
            self.reclaim(pending.allocation);
            read?;
            self.providers
                .get_mut(&provider)
                .ok_or("Unknown i386 data provider")?
                .data = ProviderData::new(bytes);
            if self.providers[&provider].data.is_none() {
                return Ok(Some(GateValue::Integer(0)));
            }
            return Ok(None);
        }
        if self.pending.is_some() {
            return Err("Overlapping i386 sequential provider reads".into());
        }
        if size > self.remaining_provider_bytes() {
            return Err("i386 data provider byte budget exceeded".into());
        }
        let allocation = self.reserve(size)?;
        let pending = PendingProvider {
            token: provider,
            allocation,
            needed: size,
            reading: false,
        };
        if callbacks.rewind != 0 {
            self.pending = Some(pending);
            return Ok(Some(GateValue::CallThenResumeGateArgs {
                address: callbacks.rewind,
                args: vec![callbacks.info],
            }));
        }
        Ok(Some(self.read_provider(callbacks, pending)))
    }

    fn read_provider(
        &mut self,
        callbacks: ProviderCallbacks,
        mut pending: PendingProvider,
    ) -> GateValue {
        pending.reading = true;
        let args = vec![
            callbacks.info,
            pending.allocation.start,
            pending.needed as u64,
        ];
        self.pending = Some(pending);
        GateValue::CallThenResumeGateArgs {
            address: callbacks.read,
            args,
        }
    }

    fn create_image(&mut self, guest: &Guest, call: GateCall) -> Result<GateValue, String> {
        let [width, height, bits, pixel_bits, stride, color] = call.args;
        let mut tail = [0; 20];
        guest.read(
            call.caller_stack
                .checked_add(24)
                .ok_or("i386 image argument overflow")?,
            &mut tail,
        )?;
        let get =
            |index: usize| u32::from_le_bytes(tail[index * 4..index * 4 + 4].try_into().unwrap());
        let (flags, provider, decode, interpolate, intent) =
            (get(0), u64::from(get(1)), get(2), get(3), get(4));
        let (width, height, stride) = (width as usize, height as usize, stride as usize);
        self.check_image_budget(width, height)?;
        let size = stride
            .checked_mul(height)
            .filter(|&bytes| bytes <= MAX_PROVIDER_BYTES)
            .ok_or("i386 image pixel stride exceeds bounds")?;
        if bits != 8 || pixel_bits != 32 || stride < width * 4 || decode != 0 || intent > 4 {
            return Err("Unsupported i386 image layout/decode array".into());
        }
        if !self.colors.contains_key(&color) {
            return Err("Invalid i386 image color space".into());
        }
        if let Some(action) =
            self.sequential_read(guest, provider, size, call.continuation_result)?
        {
            return Ok(action);
        }
        let source = self
            .providers
            .get_mut(&provider)
            .ok_or("Unknown i386 data provider")?;
        let data = source
            .data
            .as_ref()
            .ok_or("Missing i386 data provider storage")?;
        if data.bytes.len() < size {
            return Err("i386 image provider returned insufficient bytes".into());
        }
        let image = unsafe {
            CGImageCreate(
                width,
                height,
                8,
                32,
                stride,
                self.colors[&color].0.as_ptr(),
                flags,
                data.native.as_ptr(),
                ptr::null(),
                interpolate != 0,
                intent as c_int,
            )
        };
        let Some(pointer) = NonNull::new(image) else {
            return Ok(GateValue::Integer(0));
        };
        let image = Image {
            backing: ImageBacking::Native(pointer),
            width,
            height,
            refs: 1,
            provider: Some(provider),
        };
        if unsafe {
            CGImageGetWidth(image.ptr()) != width || CGImageGetHeight(image.ptr()) != height
        } {
            return Err("i386 image dimensions differ from bounded request".into());
        }
        source.refs = source
            .refs
            .checked_add(1)
            .ok_or("i386 provider reference limit exceeded")?;
        let token = self.token()?;
        self.images.insert(token, image);
        Ok(GateValue::Integer(token))
    }

    pub(super) fn invoke(
        &mut self,
        guest: &mut Guest,
        routine: CanvasCall,
        call: GateCall,
    ) -> Result<GateValue, String> {
        let [a, b, c, d, ..] = call.args;
        let result = match routine {
            CanvasCall::NewWorld => self.new_world(guest, call.args)?,
            CanvasCall::DisposeWorld => {
                let world = self
                    .worlds
                    .remove(&a)
                    .ok_or("Unknown i386 QuickDraw world")?;
                self.pixmaps.remove(&world.handle);
                self.reclaim(world.allocation);
                0
            }
            CanvasCall::WorldPixMap => {
                self.worlds
                    .get(&a)
                    .ok_or("Unknown i386 QuickDraw world")?
                    .handle
            }
            CanvasCall::PixBase
            | CanvasCall::PixBounds
            | CanvasCall::PixDepth
            | CanvasCall::PixRowBytes
            | CanvasCall::LockPixels
            | CanvasCall::UnlockPixels => {
                let world = self
                    .pixmaps
                    .get(&a)
                    .and_then(|token| self.worlds.get_mut(token))
                    .ok_or("Unknown i386 QuickDraw PixMap handle")?;
                match routine {
                    CanvasCall::PixBase => world.allocation.start,
                    CanvasCall::PixBounds => {
                        guest.write(b, &world.bounds)?;
                        b
                    }
                    CanvasCall::PixDepth => 32,
                    CanvasCall::PixRowBytes => (world.width * 4) as u64,
                    CanvasCall::LockPixels | CanvasCall::UnlockPixels => {
                        world.locked = matches!(routine, CanvasCall::LockPixels);
                        u64::from(world.locked)
                    }
                    _ => unreachable!(),
                }
            }
            CanvasCall::CreateColorSpace => {
                if self.colors.len() >= MAX_OBJECTS {
                    return Err("Too many i386 color spaces".into());
                }
                let token = self.token()?;
                self.colors.insert(token, ColorSpace::new()?);
                token
            }
            CanvasCall::ReleaseColorSpace => {
                if a != 0 {
                    self.colors
                        .remove(&a)
                        .ok_or("Unknown i386 color space token")?;
                }
                0
            }
            CanvasCall::CreateProvider => {
                let mut raw = [0; 16];
                guest.read(b, &mut raw)?;
                let callback = |index: usize| {
                    u64::from(u32::from_le_bytes(
                        raw[index * 4..index * 4 + 4].try_into().unwrap(),
                    ))
                };
                let callbacks = ProviderCallbacks {
                    info: a,
                    read: callback(0),
                    rewind: callback(2),
                    release: callback(3),
                };
                if callbacks.read == 0 {
                    return Err("i386 sequential provider requires a getBytes callback".into());
                }
                self.insert_provider(Provider {
                    data: None,
                    callbacks: Some(callbacks),
                    refs: 1,
                })?
            }
            CanvasCall::CreateProviderWithData => {
                if d != 0 {
                    return Err("i386 direct-provider release callback is unsupported".into());
                }
                if c > MAX_PROVIDER_BYTES.min(self.remaining_provider_bytes()) as u64 {
                    return Err("i386 direct-provider byte budget exceeded".into());
                }
                let mut bytes = vec![0; c as usize].into_boxed_slice();
                guest.read(b, &mut bytes)?;
                let Some(data) = ProviderData::new(bytes) else {
                    return Ok(GateValue::Integer(0));
                };
                self.insert_provider(Provider {
                    data: Some(data),
                    callbacks: None,
                    refs: 1,
                })?
            }
            CanvasCall::ReleaseProvider => return self.release_provider(a),
            CanvasCall::CreateImage => return self.create_image(guest, call),
            CanvasCall::ImageWidth => self.image_dimensions(a)?.0 as u64,
            CanvasCall::ImageHeight => self.image_dimensions(a)?.1 as u64,
            CanvasCall::RetainImage => self.retain_image(a)?,
            CanvasCall::ReleaseImage => return self.release_image(a),
            _ => return self.draw(guest, routine, call),
        };
        Ok(GateValue::Integer(result))
    }

    fn draw(
        &mut self,
        guest: &mut Guest,
        routine: CanvasCall,
        call: GateCall,
    ) -> Result<GateValue, String> {
        let [token, b, c, d, e, f] = call.args;
        let surface = self
            .surfaces
            .get_mut(&token)
            .ok_or("Unknown i386 drawing context")?;
        let context = surface.context.as_ptr();
        unsafe {
            match routine {
                CanvasCall::Save => {
                    if surface.depth >= MAX_STATE_DEPTH {
                        return Err("i386 graphics-state stack exceeded".into());
                    }
                    CGContextSaveGState(context);
                    surface.depth += 1;
                }
                CanvasCall::Restore => {
                    if surface.depth <= surface.quickdraw_depth.unwrap_or(0) {
                        return Err("i386 graphics-state stack underflow".into());
                    }
                    CGContextRestoreGState(context);
                    surface.depth -= 1;
                }
                CanvasCall::BeginPath => CGContextBeginPath(context),
                CanvasCall::ClosePath => CGContextClosePath(context),
                CanvasCall::Synchronize => CGContextSynchronize(context),
                CanvasCall::Translate => CGContextTranslateCTM(context, scalar(b)?, scalar(c)?),
                CanvasCall::Scale => CGContextScaleCTM(context, scalar(b)?, scalar(c)?),
                CanvasCall::Rotate => CGContextRotateCTM(context, scalar(b)?),
                CanvasCall::Alpha => CGContextSetAlpha(context, scalar(b)?),
                CanvasCall::LineWidth => CGContextSetLineWidth(context, scalar(b)?),
                CanvasCall::FillColor => CGContextSetRGBFillColor(
                    context,
                    scalar(b)?,
                    scalar(c)?,
                    scalar(d)?,
                    scalar(e)?,
                ),
                CanvasCall::StrokeColor => CGContextSetRGBStrokeColor(
                    context,
                    scalar(b)?,
                    scalar(c)?,
                    scalar(d)?,
                    scalar(e)?,
                ),
                CanvasCall::Move => CGContextMoveToPoint(context, scalar(b)?, scalar(c)?),
                CanvasCall::Line => CGContextAddLineToPoint(context, scalar(b)?, scalar(c)?),
                CanvasCall::TextPosition => {
                    CGContextSetTextPosition(context, scalar(b)?, scalar(c)?)
                }
                CanvasCall::GetTextPosition => {
                    let point = CGContextGetTextPosition(context);
                    // Darwin i386 returns an eight-byte CGPoint in EDX:EAX.
                    guest.set_i386_secondary_return((point.y as f32).to_bits())?;
                    return Ok(GateValue::Integer(u64::from((point.x as f32).to_bits())));
                }
                CanvasCall::Clip => CGContextClipToRect(context, rect([b, c, d, e])?),
                CanvasCall::Clear => CGContextClearRect(context, rect([b, c, d, e])?),
                CanvasCall::Fill => CGContextFillRect(context, rect([b, c, d, e])?),
                CanvasCall::DrawImage => {
                    let image = self.images.get(&f).ok_or("Unknown i386 drawing image")?;
                    CGContextDrawImage(context, rect([b, c, d, e])?, image.ptr());
                }
                CanvasCall::Antialias => CGContextSetShouldAntialias(context, b != 0),
                CanvasCall::DrawPath => {
                    if b > 4 {
                        return Err("Invalid i386 path drawing mode".into());
                    }
                    CGContextDrawPath(context, b as c_int);
                }
                CanvasCall::TextMode => {
                    if b > 7 {
                        return Err("Invalid i386 text drawing mode".into());
                    }
                    CGContextSetTextDrawingMode(context, b as c_int);
                }
                CanvasCall::FillSpace | CanvasCall::StrokeSpace => {
                    let color = self
                        .colors
                        .get(&b)
                        .ok_or("Unknown i386 drawing color space")?
                        .0;
                    if matches!(routine, CanvasCall::FillSpace) {
                        CGContextSetFillColorSpace(context, color.as_ptr());
                    } else {
                        CGContextSetStrokeColorSpace(context, color.as_ptr());
                    }
                }
                CanvasCall::Font => {
                    let name = guest_cstring(guest, b)?;
                    let size = scalar(c)?;
                    if !(0.0..=1024.0).contains(&size) || d > 1 {
                        return Err("Invalid i386 drawing font".into());
                    }
                    CGContextSelectFont(context, name.as_ptr(), size, d as c_int);
                }
                CanvasCall::Text => {
                    if c > 65_536 {
                        return Err("Oversized i386 drawing text".into());
                    }
                    let mut bytes = vec![0; c as usize];
                    guest.read(b, &mut bytes)?;
                    CGContextShowText(context, bytes.as_ptr().cast(), bytes.len());
                }
                CanvasCall::TextMatrix => {
                    let mut ty = [0; 4];
                    guest.read(
                        call.caller_stack
                            .checked_add(24)
                            .ok_or("i386 text matrix argument overflow")?,
                        &mut ty,
                    )?;
                    CGContextSetTextMatrix(
                        context,
                        Transform {
                            a: scalar(b)?,
                            b: scalar(c)?,
                            c: scalar(d)?,
                            d: scalar(e)?,
                            tx: scalar(f)?,
                            ty: scalar(u64::from(u32::from_le_bytes(ty)))?,
                        },
                    );
                }
                CanvasCall::LineDash => {
                    if d > 256 {
                        return Err("Oversized i386 line dash".into());
                    }
                    let mut bytes = vec![0; d as usize * 4];
                    guest.read(c, &mut bytes)?;
                    let lengths = bytes
                        .chunks_exact(4)
                        .map(|word| scalar(u64::from(u32::from_le_bytes(word.try_into().unwrap()))))
                        .collect::<Result<Vec<_>, _>>()?;
                    if lengths.iter().any(|&value| value < 0.0)
                        || (!lengths.is_empty() && lengths.iter().all(|&value| value == 0.0))
                    {
                        return Err("Invalid i386 line dash lengths".into());
                    }
                    CGContextSetLineDash(context, scalar(b)?, lengths.as_ptr(), lengths.len());
                }
                _ => return Err("Unknown i386 Quartz drawing operation".into()),
            }
        }
        Ok(GateValue::Integer(0))
    }
}

fn scalar(word: u64) -> Result<f64, String> {
    let value = f64::from(f32::from_bits(word as u32));
    if value.is_finite() {
        Ok(value)
    } else {
        Err("Non-finite i386 drawing argument".into())
    }
}

fn rect([x, y, width, height]: [u64; 4]) -> Result<Rect, String> {
    Ok(Rect {
        x: scalar(x)?,
        y: scalar(y)?,
        width: scalar(width)?,
        height: scalar(height)?,
    })
}

fn guest_cstring(guest: &Guest, start: u64) -> Result<CString, String> {
    const MAX_NAME: usize = 1024;
    let mut output = Vec::new();
    let mut bytes = [0; MAX_NAME];
    while output.len() < MAX_NAME {
        let address = start
            .checked_add(output.len() as u64)
            .ok_or("i386 drawing font address overflow")?;
        let count = (PAGE_SIZE - address as usize % PAGE_SIZE).min(MAX_NAME - output.len());
        guest.read(address, &mut bytes[..count])?;
        if let Some(end) = bytes[..count].iter().position(|&byte| byte == 0) {
            output.extend_from_slice(&bytes[..end]);
            return CString::new(output).map_err(|_| "Invalid i386 drawing font name".into());
        }
        output.extend_from_slice(&bytes[..count]);
    }
    Err("Unterminated i386 drawing font name".into())
}

fn pixel_bytes(width: usize, height: usize) -> Result<usize, String> {
    if !(1..=MAX_DIMENSION).contains(&width)
        || !(1..=MAX_DIMENSION).contains(&height)
        || width * height > MAX_PIXELS
    {
        return Err("Invalid i386 canvas/image dimensions".into());
    }
    Ok(width * height * 4)
}

fn bitmap_context(
    pixels: &mut [u8],
    width: usize,
    height: usize,
    flags: u32,
) -> Result<NonNull<c_void>, String> {
    let color = ColorSpace::new()?;
    let context = unsafe {
        CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            color.0.as_ptr(),
            flags,
        )
    };
    NonNull::new(context).ok_or_else(|| "Could not allocate i386 bitmap context".into())
}

fn encode_png(width: usize, height: usize, pixels: &[u8]) -> Result<Vec<u8>, String> {
    let mut raw = Vec::with_capacity(height * (width * 4 + 1));
    for row in pixels.chunks_exact(width * 4) {
        raw.push(0); // PNG filter: none.
        for rgba in row.chunks_exact(4) {
            let alpha = u32::from(rgba[3]);
            if (1..255).contains(&alpha) {
                for channel in &rgba[..3] {
                    raw.push(((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8);
                }
                raw.push(rgba[3]);
            } else {
                raw.extend_from_slice(rgba);
            }
        }
    }
    let mut length = unsafe { compressBound(raw.len() as c_ulong) };
    let mut compressed = vec![0; length as usize];
    let status = unsafe {
        compress2(
            compressed.as_mut_ptr(),
            &mut length,
            raw.as_ptr(),
            raw.len() as c_ulong,
            -1,
        )
    };
    if status != 0 || length as usize + 57 > MAX_PNG_BYTES {
        return Err("Could not encode bounded i386 editor PNG".into());
    }
    let mut output = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = [0; 13];
    header[..4].copy_from_slice(&(width as u32).to_be_bytes());
    header[4..8].copy_from_slice(&(height as u32).to_be_bytes());
    header[8..10].copy_from_slice(&[8, 6]);
    png_chunk(&mut output, b"IHDR", &header);
    png_chunk(&mut output, b"IDAT", &compressed[..length as usize]);
    png_chunk(&mut output, b"IEND", &[]);
    Ok(output)
}

fn png_chunk(output: &mut Vec<u8>, kind: &[u8; 4], content: &[u8]) {
    output.extend_from_slice(&(content.len() as u32).to_be_bytes());
    let start = output.len();
    output.extend_from_slice(kind);
    output.extend_from_slice(content);
    let crc = unsafe { crc32(0, output[start..].as_ptr(), (content.len() + 4) as u32) };
    output.extend_from_slice(&(crc as u32).to_be_bytes());
}
