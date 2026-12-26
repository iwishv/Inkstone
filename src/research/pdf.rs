//! Rasterize one cropped PDF page at twice its display resolution using Quartz.
use std::{ffi::c_void, ptr};
type Ref = *mut c_void;
#[repr(C)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGDataProviderCreateWithData(
        info: Ref,
        data: *const u8,
        len: usize,
        release: Option<unsafe extern "C" fn(Ref, *const u8, usize)>,
    ) -> Ref;
    fn CGDataProviderRelease(p: Ref);
    fn CGPDFDocumentCreateWithProvider(p: Ref) -> Ref;
    fn CGPDFDocumentRelease(p: Ref);
    fn CGPDFDocumentGetNumberOfPages(p: Ref) -> usize;
    fn CGPDFDocumentGetPage(p: Ref, n: usize) -> Ref;
    fn CGPDFPageGetBoxRect(p: Ref, kind: i32) -> Rect;
    fn CGColorSpaceCreateDeviceRGB() -> Ref;
    fn CGColorSpaceRelease(p: Ref);
    fn CGBitmapContextCreate(
        data: *mut u8,
        w: usize,
        h: usize,
        bits: usize,
        row: usize,
        space: Ref,
        info: u32,
    ) -> Ref;
    fn CGContextScaleCTM(ctx: Ref, x: f64, y: f64);
    fn CGContextTranslateCTM(ctx: Ref, x: f64, y: f64);
    fn CGContextDrawPDFPage(ctx: Ref, page: Ref);
    fn CGContextRelease(ctx: Ref);
}
struct Owned(Ref, unsafe extern "C" fn(Ref));
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}
fn owned(p: Ref, release: unsafe extern "C" fn(Ref)) -> Option<Owned> {
    if p.is_null() {
        None
    } else {
        Some(Owned(p, release))
    }
}
pub fn raster(bytes: &[u8]) -> Option<image::RgbaImage> {
    // All Quartz objects are released before the backing slices leave scope.
    // GPUI consumes little-endian premultiplied BGRA (alpha first).
    unsafe {
        let data = owned(
            CGDataProviderCreateWithData(ptr::null_mut(), bytes.as_ptr(), bytes.len(), None),
            CGDataProviderRelease,
        )?;
        let doc = owned(
            CGPDFDocumentCreateWithProvider(data.0),
            CGPDFDocumentRelease,
        )?;
        if CGPDFDocumentGetNumberOfPages(doc.0) != 1 {
            return None;
        }
        let page = CGPDFDocumentGetPage(doc.0, 1);
        if page.is_null() {
            return None;
        }
        let r = CGPDFPageGetBoxRect(page, 0);
        let scale = f64::from(crate::latex::RASTER_SCALE);
        let w = (scale * r.width).ceil() as usize;
        let h = (scale * r.height).ceil() as usize;
        if !(1..=12000).contains(&w)
            || !(1..=4000).contains(&h)
            || w * h > 4_000_000
            || !r.x.is_finite()
            || !r.y.is_finite()
        {
            return None;
        }
        let mut pixels = vec![0u8; 4 * w * h];
        let cs = owned(CGColorSpaceCreateDeviceRGB(), CGColorSpaceRelease)?;
        let ctx = owned(
            CGBitmapContextCreate(pixels.as_mut_ptr(), w, h, 8, 4 * w, cs.0, 0x2002),
            CGContextRelease,
        )?;
        CGContextScaleCTM(ctx.0, scale, scale);
        CGContextTranslateCTM(ctx.0, -r.x, -r.y);
        CGContextDrawPDFPage(ctx.0, page);
        drop(ctx);
        image::RgbaImage::from_raw(w as u32, h as u32, pixels)
    }
}
