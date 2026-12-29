use super::*;
#[derive(Default, Clone, Copy, PartialEq)]
enum Scope {
    #[default]
    All,
    Local,
    Incoming,
    Outgoing,
}
#[derive(Default)]
pub(super) struct Graph {
    edges: Vec<(usize, usize)>,
    center: Option<usize>,
    scope: Scope,
    zoom: f32,
    offsets: HashMap<usize, Point<Pixels>>,
    drag: Option<(Option<usize>, Point<Pixels>, Point<Pixels>)>,
    pan: Point<Pixels>,
}
impl Graph {
    pub(super) fn build(
        root: PathBuf,
        active: Option<(PathBuf, String)>,
    ) -> (Vec<Choice>, String, Self) {
        let idx = Index::build(&root);
        let mut graph = Self {
            zoom: 1.,
            ..Default::default()
        };
        let mut partial = idx.partial;
        let mut items = Vec::new();
        let mut remaining = 32 * 1024 * 1024usize;
        let mut pairs = std::collections::BTreeSet::new();
        for (i, name) in idx.paths.iter().enumerate() {
            let p = root.join(name);
            items.push(Choice {
                caption: name.clone(),
                detail: idx.title(i),
                path: Some(p.clone()),
                insert: None,
            });
            let text = if let Some((_, t)) = active.as_ref().filter(|(path, _)| path == &p) {
                graph.center = Some(i);
                t.clone()
            } else if remaining > 0 {
                let Ok(t) = agent::work::resolve(&root, name).and_then(|p| agent::work::read(&p))
                else {
                    partial = true;
                    continue;
                };
                remaining = remaining.saturating_sub(t.len());
                t
            } else {
                partial = true;
                continue;
            };
            for (_, name) in links(&text) {
                if let [j] = idx.candidates(&name)
                    && i != *j
                {
                    pairs.insert((i, *j));
                }
            }
        }
        graph.edges = pairs.into_iter().collect();
        (
            items,
            if partial {
                "部分文件未索引".into()
            } else {
                String::new()
            },
            graph,
        )
    }
    pub(super) fn filter(&self, ranked: &mut Vec<(usize, usize)>) {
        let mut near = std::collections::HashSet::new();
        if let Some(c) = self.center {
            near.insert(c);
            for &(a, b) in &self.edges {
                if (a == c && self.scope != Scope::Incoming)
                    || (b == c && self.scope != Scope::Outgoing)
                {
                    near.insert(a);
                    near.insert(b);
                }
            }
            if self.scope != Scope::All {
                ranked.retain(|(_, i)| near.contains(i));
            }
            ranked.sort_by_key(|&(rank, i)| (rank, i != c, !near.contains(&i)));
        }
    }
}
impl Editor {
    pub(super) fn graph_view(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let n = &self.nav;
        let g = &n.graph;
        let z = g.zoom.max(0.35);
        let mid = point(
            (w.viewport_size().width - px(64.)) * 0.5,
            (w.viewport_size().height - px(152.)) * 0.5,
        ) + g.pan;
        let mut positions = HashMap::new();
        for (i, id) in n.shown.iter().enumerate() {
            let radius = if i == 0 {
                0.
            } else {
                (i as f32).sqrt() * 83. + 36.
            };
            let angle = i as f32 * 2.39996;
            let offset = g.offsets.get(id).copied().unwrap_or_default();
            positions.insert(
                *id,
                mid + (point(
                    px(radius * 1.36 * angle.cos()),
                    px(radius * 0.86 * angle.sin()),
                ) + offset)
                    * z,
            );
        }
        let lines: Vec<_> = g
            .edges
            .iter()
            .filter_map(|(a, b)| Some((*positions.get(a)?, *positions.get(b)?)))
            .collect();
        let mut surface = div()
            .id("network")
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(ink::hover())
            .rounded_md()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let mut path = PathBuilder::stroke(px(1.4));
                        for (a, b) in lines {
                            path.move_to(bounds.origin + a);
                            path.line_to(bounds.origin + b);
                        }
                        if let Ok(p) = path.build() {
                            w.paint_path(p, ink::muted());
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, _| {
                    let g = &mut s.nav.graph;
                    g.drag = Some((None, e.position, g.pan));
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                let g = &mut s.nav.graph;
                if e.pressed_button == Some(MouseButton::Left)
                    && let Some((id, start, base)) = g.drag
                {
                    let delta = e.position - start;
                    if let Some(id) = id {
                        g.offsets.insert(id, base + delta * (1. / g.zoom));
                    } else {
                        g.pan = base + delta;
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, w, cx| {
                    if let Some((Some(id), start, _)) = s.nav.graph.drag.take()
                        && (start.x - e.position.x).abs() + (start.y - e.position.y).abs() < px(5.)
                        && let Some(i) = s.nav.shown.iter().position(|v| *v == id)
                    {
                        s.choose_nav(i, w, cx);
                    }
                }),
            );
        for &id in &n.shown {
            let p = positions[&id];
            let current = Some(id) == g.center;
            surface = surface.child(
                div()
                    .id(("node", id))
                    .absolute()
                    .left(p.x - px(55.))
                    .top(p.y - px(14.))
                    .w(px(110.))
                    .h(px(28.))
                    .rounded_full()
                    .px_2()
                    .py_1()
                    .truncate()
                    .text_xs()
                    .cursor_pointer()
                    .bg(if current { ink::accent() } else { ink::paper() })
                    .text_color(if current { rgb(0xffffff) } else { ink::text() })
                    .border_1()
                    .border_color(ink::line())
                    .child(n.items[id].detail.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let g = &mut s.nav.graph;
                            g.drag = Some((
                                Some(id),
                                e.position,
                                g.offsets.get(&id).copied().unwrap_or_default(),
                            ));
                        }),
                    ),
            );
        }

        let mut bar = div()
            .flex()
            .items_center()
            .gap_2()
            .child(crate::locale::tr("关系图谱"))
            .child(div().flex_1().child(Input::new(&n.input)));
        for (label, factor) in [("−", 0.8), ("＋", 1.25), ("复位", 0.)] {
            bar = bar.child(button(label).on_click(cx.listener(move |s, _, _, cx| {
                let g = &mut s.nav.graph;
                if factor == 0. {
                    g.zoom = 1.;
                    g.pan = Default::default();
                    g.offsets.clear();
                } else {
                    g.zoom = (g.zoom * factor).clamp(0.35, 4.);
                }
                cx.notify();
            })));
        }
        if g.center.is_some() {
            for (label, scope) in [
                ("全部", Scope::All),
                ("局部", Scope::Local),
                ("反链", Scope::Incoming),
                ("出链", Scope::Outgoing),
            ] {
                bar = bar.child(
                    button(label)
                        .when(g.scope == scope, |d| d.bg(ink::active()))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.nav.graph.scope = scope;
                            s.nav.filter(cx);
                            cx.notify();
                        })),
                );
            }
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(ink::paper())
            .p_8()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                bar.child(button("关闭").on_click(cx.listener(|s, _, w, cx| s.close_nav(w, cx)))),
            )
            .child(surface)
            .child(div().text_xs().text_color(ink::muted()).child(format!(
                "显示 {} / {} 篇 · 最多 100 个节点 · 反链：引用本篇 · 出链：本篇引用 · 点击打开   {}",
                n.shown.len(),
                n.items.len(),
                n.status
            )))
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn local_graph() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        for name in ["a.md", "b.md", "c.md"] {
            std::fs::write(root.join(name), "").unwrap();
        }
        let (_, _, mut g) =
            super::Graph::build(root.clone(), Some((root.join("a.md"), "[[b]]".into())));
        g.scope = super::Scope::Local;
        let mut all = vec![(0, 0), (0, 1), (0, 2)];
        g.filter(&mut all);
        assert_eq!(all, [(0, 0), (0, 1)]);
        std::fs::write(root.join("c.md"), "[[a]]").unwrap();
        let (_, _, mut g) =
            super::Graph::build(root.clone(), Some((root.join("a.md"), "[[b]]".into())));
        assert!(g.edges.contains(&(2, 0)));
        assert!(g.edges.contains(&(0, 1)));
        g.scope = super::Scope::Incoming;
        let mut all = vec![(0, 0), (0, 1), (0, 2)];
        g.filter(&mut all);
        assert_eq!(all, [(0, 0), (0, 2)]);
        g.scope = super::Scope::Outgoing;
        let mut all = vec![(0, 0), (0, 1), (0, 2)];
        g.filter(&mut all);
        assert_eq!(all, [(0, 0), (0, 1)]);
    }
}
