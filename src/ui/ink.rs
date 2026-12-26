use gpui::{Rgba, rgb};
use std::cell::Cell;

// The native application and GPUI components share one appearance on the UI thread.
thread_local! { static DARK:Cell<bool>=const {Cell::new(false)}; }
thread_local! { static COLORS:Cell<Option<[u32;3]>>=const {Cell::new(None)}; }
pub fn set_custom(value: Option<[u32; 3]>) {
    COLORS.set(value);
}
pub fn custom() -> Option<[u32; 3]> {
    COLORS.get()
}
fn tint(base: Rgba, amount: f32) -> Rgba {
    let Some(p) = custom() else {
        return base;
    };
    let mut bg = rgb(p[0]);
    let fg = rgb(p[2]);
    bg.r += (fg.r - bg.r) * amount;
    bg.g += (fg.g - bg.g) * amount;
    bg.b += (fg.b - bg.b) * amount;
    bg
}
pub fn set_dark(value: bool) {
    DARK.set(value);
}
pub fn dark() -> bool {
    DARK.get()
}
pub fn pair(light: u32, night: u32) -> Rgba {
    rgb(if dark() { night } else { light })
}
pub fn paper() -> Rgba {
    custom()
        .map(|p| rgb(p[0]))
        .unwrap_or_else(|| pair(0xfcfcfa, 0x191d20))
}
pub fn text() -> Rgba {
    custom()
        .map(|p| rgb(p[1]))
        .unwrap_or_else(|| pair(0x23332f, 0xe5eae7))
}
pub fn muted() -> Rgba {
    pair(0x586c64, 0xa6b7b2)
}
pub fn line() -> Rgba {
    tint(pair(0xe0e7e3, 0x343e40), 0.22)
}
pub fn sidebar() -> Rgba {
    tint(pair(0xf3f5f2, 0x14191b), 0.05)
}
pub fn hover() -> Rgba {
    tint(pair(0xe6ede8, 0x2b3435), 0.1)
}
pub fn active() -> Rgba {
    tint(pair(0xdbebe3, 0x23483e), 0.18)
}
pub fn accent() -> Rgba {
    custom()
        .map(|p| rgb(p[2]))
        .unwrap_or_else(|| pair(0x14644f, 0x8cdcc1))
}
pub fn selection() -> Rgba {
    tint(pair(0xb6e1d0, 0x335f57), 0.28)
}
pub fn code() -> Rgba {
    tint(pair(0xedf2ef, 0x263332), 0.08)
}
pub fn current() -> Rgba {
    tint(pair(0xf6f8f5, 0x202829), 0.06)
}
pub fn danger() -> Rgba {
    pair(0xa04035, 0xff9e91)
}
pub fn search() -> Rgba {
    pair(0xfffbef, 0x302c22)
}
pub fn match_bg() -> Rgba {
    pair(0xffecaa, 0x624c1f)
}
pub fn hit() -> Rgba {
    pair(0xffbe64, 0x92541c)
}
