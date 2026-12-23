use gpui::{Rgba, rgb};
use std::cell::Cell;

// The native application and GPUI components share one appearance on the UI thread.
thread_local! { static DARK:Cell<bool>=const {Cell::new(false)}; }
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
    pair(0xfcfcfa, 0x191d20)
}
pub fn text() -> Rgba {
    pair(0x23332f, 0xe5eae7)
}
pub fn muted() -> Rgba {
    pair(0x586c64, 0xa6b7b2)
}
pub fn line() -> Rgba {
    pair(0xe0e7e3, 0x343e40)
}
pub fn sidebar() -> Rgba {
    pair(0xf3f5f2, 0x14191b)
}
pub fn hover() -> Rgba {
    pair(0xe6ede8, 0x2b3435)
}
pub fn active() -> Rgba {
    pair(0xdbebe3, 0x23483e)
}
pub fn accent() -> Rgba {
    pair(0x14644f, 0x8cdcc1)
}
pub fn selection() -> Rgba {
    pair(0xb6e1d0, 0x335f57)
}
pub fn code() -> Rgba {
    pair(0xedf2ef, 0x263332)
}
pub fn current() -> Rgba {
    pair(0xf6f8f5, 0x202829)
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
