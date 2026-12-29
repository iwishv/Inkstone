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
    (
        "open-dir",
        "M2 18V6Q2 4 4 4H9L12 7H19Q21 7 21 9V10 M2 19L5 11H22L19 19Q19 20 17 20H4Q2 20 2 18",
    ),
    ("add", "M5 12H19M12 5V19"),
    ("close", "M6 6L18 18M18 6L6 18"),
    ("pin", "M15 3L21 9M16 4L9 9L5 9L15 19L15 15L20 8M10 14L3 21"),
    ("notes", "M4 4H20V20H4Z M8 4V20 M12 9H16 M12 13H15"),
    ("outline", "M3 5H5M9 5H21M3 12H5M9 12H21M3 19H5M9 19H21"),
    ("recent", "M3 11A9 9 0 1 1 5 18M3 5V11H9 M12 7V12L16 14"),
    (
        "refresh",
        "M20 10A8 8 0 0 0 5 8L3 11M3 5V11H9M4 14A8 8 0 0 0 19 16L21 13M21 19V13H15",
    ),
    ("new-note", "M14 3H5V21H19V8L14 3V8H19M9 14H15M12 11V17"),
    (
        "new-folder",
        "M2 19V5H10L12 8H22V19H2Z M9 13.5H15 M12 10.5V16.5",
    ),
    (
        "links",
        "M10 13A4 4 0 0 1 10 7L14 3A5 5 0 0 1 21 10L18 13 M14 11A4 4 0 0 1 14 17L10 21A5 5 0 0 1 3 14L6 11",
    ),
    (
        "versions",
        "M3 7V3M3 7H7 M3 7A10 10 0 1 1 3 17 M12 7V12L16 15",
    ),
    ("update", "M12 3V16 M6 10L12 16L18 10 M4 20H20"),
    ("exit-focus", "M9 3V9H3 M15 3V9H21 M3 15H9V21 M15 21V15H21"),
    ("right-panel", "M3 4H21V20H3Z M15 4V20"),
    ("fmt-undo", "M9 5L3 11L9 17 M3 11H14Q21 11 21 19"),
    ("fmt-redo", "M15 5L21 11L15 17 M21 11H10Q3 11 3 19"),
    (
        "fmt-paragraph",
        "M20 4H9A5 5 0 0 0 9 14H11 M11 4V20 M16 4V20",
    ),
    ("fmt-h1", "M3 5V19 M12 5V19 M3 12H12 M16 13L19 11V20"),
    (
        "fmt-h2",
        "M3 5V19 M12 5V19 M3 12H12 M16 13Q17 10 20 11Q23 12 20 15L16 20H22",
    ),
    (
        "fmt-h3",
        "M3 5V19 M12 5V19 M3 12H12 M16 11H21L18 15Q22 14 21 18Q20 21 16 19",
    ),
    (
        "fmt-bold",
        "M6 4H13A4 4 0 0 1 13 12H6Z M6 12H14A4 4 0 0 1 14 20H6Z M7 4V20",
    ),
    ("fmt-italic", "M11 4H19 M5 20H13 M15 4L9 20"),
    (
        "fmt-strike",
        "M18 7C17 3 7 2 7 8Q7 10 10 11 M15 13C22 16 16 23 7 19L6 17 M3 12H21",
    ),
    ("fmt-code", "M8 6L2 12L8 18 M16 6L22 12L16 18"),
    ("fmt-math", "M19 7V4H5L13 12L5 20H19V17"),
    (
        "fmt-quote",
        "M4 6H10V12Q10 17 4 19L7 12H4Z M14 6H20V12Q20 17 14 19L17 12H14Z",
    ),
    (
        "fmt-bullets",
        "M3 6H4 M3 12H4 M3 18H4 M9 6H21 M9 12H21 M9 18H21",
    ),
    (
        "fmt-numbers",
        "M3 5L5 4V9 M3 14Q5 12 6 14L3 19H6 M10 7H21 M10 16H21",
    ),
    ("fmt-task", "M20 12V20H4V4H15 M8 11L12 15L21 5"),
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
pub fn tool(name: &'static str, label: &'static str, selected: bool) -> Stateful<Div> {
    let label = crate::locale::tr(label);
    let shortcut = match name {
        "add" => "⌘T",
        "open-dir" => "⌘⇧O",
        "folder" => "⌘O",
        "save" => "⌘S",
        "prefs" => "⌘,",
        "search" => "⌘F",
        _ => "",
    };
    let hint = if shortcut.is_empty() {
        label.to_owned()
    } else {
        platform::hint(&format!("{label}  {shortcut}"))
    };
    div()
        .id(name)
        .flex_shrink_0()
        .flex()
        .size(px(28.))
        .justify_center()
        .items_center()
        .rounded(px(5.))
        .cursor_pointer()
        .text_sm()
        .text_color(ink::muted())
        .hover(|d| d.bg(ink::hover()).text_color(ink::accent()))
        .when(selected, |d| d.bg(ink::active()))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(icon(name).when(selected, |i| i.text_color(ink::accent())))
        .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(hint.clone()).build(w, cx))
}
