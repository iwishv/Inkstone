use super::*;
use document::tex::Atom;

fn row(items: &[Atom], size: f32) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .children(items.iter().map(|a| atom(a, size)))
}
fn atom(a: &Atom, size: f32) -> Div {
    let small = (size * 0.7).max(10.);
    let big = matches!(a.symbol.as_str(), "∑" | "∏");
    let mut base = div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .text_size(px(size))
        .line_height(px(size * 1.2))
        .when(a.bold, |d| d.font_weight(FontWeight::BOLD))
        .when(
            matches!(
                a.symbol.as_str(),
                "+" | "-" | "=" | "·" | "∘" | "×" | "⊗" | "⊙" | "≤" | "≥"
            ),
            |d| d.px(px(size * 0.16)),
        );
    if big {
        return base
            .flex_col()
            .px(px(4.))
            .child(row(&a.upper, small))
            .child(
                div()
                    .text_size(px(size * 1.45))
                    .line_height(px(size * 1.6))
                    .child(a.symbol.clone()),
            )
            .child(row(&a.lower, small));
    }
    if !a.denominator.is_empty() {
        base = base
            .flex_col()
            .mx_1()
            .child(row(&a.body, small))
            .child(div().w_full().h(px(1.)).bg(rgb(0x165c51)))
            .child(row(&a.denominator, small));
    } else {
        if a.hat {
            base = base.flex_col().child(
                div()
                    .text_size(px(small))
                    .line_height(px(size * 0.42))
                    .child("ˆ"),
            );
        }
        if !a.symbol.is_empty() {
            base = base.child(a.symbol.clone());
        }
        if !a.body.is_empty() {
            base = base.child(row(&a.body, size).when(a.symbol == "√", |d| {
                d.border_t_1().border_color(rgb(0x165c51))
            }));
        }
    }
    let mut group = div().flex().flex_shrink_0().items_center().child(base);
    if !a.upper.is_empty() || !a.lower.is_empty() {
        group = group.child(
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .child(row(&a.upper, small).min_h(px(small)))
                .child(row(&a.lower, small).min_h(px(small))),
        );
    }
    group
}
pub fn draw(items: &[Atom], index: usize) -> Div {
    let mut terms = div()
        .flex()
        .items_center()
        .justify_center()
        .flex_wrap()
        .gap_y_2()
        .w_full();
    let mut start = 0;
    for i in 1..=items.len() {
        if i == items.len() || items[i].symbol == "+" {
            terms = terms.child(row(&items[start..i], 21.));
            start = i;
        }
    }
    div()
        .w_full()
        .py_2()
        .text_color(rgb(0x165c51))
        .font_family("Times New Roman")
        .child(
            div()
                .id(("equation", index))
                .w_full()
                .overflow_x_scroll()
                .child(terms),
        )
}
