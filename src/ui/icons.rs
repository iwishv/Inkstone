use super::*;
use std::borrow::Cow;

// Small monochrome toolbar symbols, embedded so the .app needs no asset directory.
pub struct Icons;
const PATHS: &[(&str, &str)] = &[
    (
        "agent",
        "M10 4Q10 12 2 13Q10 14 10 22Q11 14 19 13Q11 12 10 4Z M19 2V8 M16 5H22",
    ),
    (
        "panel",
        "M4 4H20Q22 4 22 6V18Q22 20 20 20H4Q2 20 2 18V6Q2 4 4 4Z M9 4V20 M5 8H6 M5 12H6",
    ),
    (
        "search",
        "M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15 15L21 21",
    ),
    ("code", "M7 7L2 12L7 17 M17 7L22 12L17 17 M14 4L10 20"),
    ("file", "M5 3H14L19 8V21H5Z M14 3V8H19 M8 12H16 M8 16H14"),
    (
        "folder",
        "M2 18V6Q2 4 4 4H9L12 7H20Q22 7 22 9V18Q22 20 20 20H4Q2 20 2 18Z M2 10H22",
    ),
    (
        "save",
        "M5 3H16L21 8V19Q21 21 19 21H5Q3 21 3 19V5Q3 3 5 3Z M8 3V9H15V3 M7 21V14H17V21",
    ),
    (
        "prefs",
        "M3 7H7 M13 7H21 M3 17H12 M18 17H21 M13 7A3 3 0 1 1 7 7A3 3 0 1 1 13 7 M18 17A3 3 0 1 1 12 17A3 3 0 1 1 18 17",
    ),
    ("down", "M6 9L12 15L18 9"),
    ("right", "M9 6L15 12L9 18"),
];
impl AssetSource for Icons {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(PATHS.iter().find(|(name,_)|*name==path).map(|(_,d)|Cow::Owned(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path d="{d}" stroke="black" stroke-width="1.8" fill="none" stroke-linecap="round" stroke-linejoin="round"/></svg>"#).into_bytes())))
    }
    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(PATHS.iter().map(|(n, _)| (*n).into()).collect())
    }
}
pub fn icon(name: &'static str) -> Svg {
    // GPUI's SVG painter skips elements without an explicit foreground.
    svg()
        .path(name)
        .size(px(16.))
        .flex_shrink_0()
        .text_color(ink::muted())
}
#[cfg(test)]
mod tests {
    use super::{Icons, PATHS, icon};
    use gpui::{AssetSource, Styled};
    #[test]
    fn toolbar_symbols_have_assets_and_paint_color() {
        for &(name, _) in PATHS {
            assert!(Icons.load(name).unwrap().is_some());
            assert!(
                icon(name)
                    .text_style()
                    .as_ref()
                    .and_then(|s| s.color)
                    .is_some(),
                "invisible icon: {name}"
            );
        }
    }
}
pub fn tool(
    name: &'static str,
    label: &'static str,
    selected: bool,
    show_label: bool,
) -> Stateful<Div> {
    let label = crate::locale::tr(label);
    div()
        .id(name)
        .flex_shrink_0()
        .flex()
        .h(px(30.))
        .gap_1()
        .when(show_label, |d| d.px_2())
        .when(!show_label, |d| d.w(px(30.)))
        .justify_center()
        .items_center()
        .rounded_md()
        .cursor_pointer()
        .text_sm()
        .text_color(ink::muted())
        .hover(|d| d.bg(ink::hover()).text_color(ink::accent()))
        .when(selected, |d| d.text_color(ink::accent()).bg(ink::active()))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(icon(name).when(selected, |i| i.text_color(ink::accent())))
        .when(show_label, |d| d.child(label))
        .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(label).build(w, cx))
}
