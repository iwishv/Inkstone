use crate::*;
pub(crate) mod code;
pub(crate) mod context;
mod guide;
pub(crate) mod icons;
pub(crate) mod ink;
mod layout;
pub(crate) mod library;
pub(crate) mod panels;
mod preview;
pub(crate) mod sidebar;
pub(crate) use preview::styled;
pub(crate) fn button(name: &'static str) -> Stateful<Div> {
    button_base(name).hover(|d| d.bg(ink::hover()))
}
pub(crate) fn button_base(name: &'static str) -> Stateful<Div> {
    div()
        .id(name)
        .flex_shrink_0()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .cursor_pointer()
        .py_1()
        .px_3()
        .rounded_md()
        .text_sm()
        .text_color(ink::accent())
        .child(crate::locale::tr(name))
}
pub(crate) const TITLE_HEIGHT: f32 = 38.;
