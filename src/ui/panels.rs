use super::*;
use serde::{Deserialize, Serialize};

pub(crate) const GRIP: f32 = 5.;
pub(super) const DEFAULT_DIRECTORY: f32 = 220.;
const DIRECTORY: f32 = 186.;
const ASSISTANT: f32 = 294.;

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub(crate) struct Sizes {
    directory: f32,
    assistant: f32,
    horizontal: f32,
    vertical: f32,
}
impl Default for Sizes {
    fn default() -> Self {
        Self {
            directory: DEFAULT_DIRECTORY,
            assistant: 338.,
            horizontal: 0.5,
            vertical: 0.5,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Edge {
    Directory,
    AiPanel,
    Horizontal,
    Vertical,
}
use Edge::*;

#[derive(Clone, Copy)]
struct Drag {
    edge: Edge,
    origin: Point<Pixels>,
    start: f32,
    limit: f32,
    extent: f32,
    min_ratio: f32,
}

pub(crate) struct Panels {
    sizes: Sizes,
    fallback: Sizes,
    roots: Vec<(PathBuf, Sizes)>,
    active_root: Option<PathBuf>,
    file: Option<PathBuf>,
    drag: Option<Drag>,
    pub(super) height: std::cell::Cell<f32>,
}
impl Default for Panels {
    fn default() -> Self {
        let file = if cfg!(any(test, feature = "layout-test")) {
            None
        } else {
            platform::data_path("panels.json")
        };
        Self::load(file)
    }
}
impl Panels {
    pub(crate) fn snapshot_sizes(&self) -> Sizes {
        self.sizes
    }
    pub(crate) fn resume_sizes(&mut self, s: Sizes) {
        self.drag = None;
        self.sizes = Sizes {
            directory: s.directory.clamp(DIRECTORY, 4000.),
            assistant: s.assistant.clamp(ASSISTANT, 4000.),
            horizontal: s.horizontal.clamp(0.05, 0.95),
            vertical: s.vertical.clamp(0.05, 0.95),
        };
    }
    fn load(file: Option<PathBuf>) -> Self {
        let sizes = file
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        let roots = file
            .as_ref()
            .and_then(|p| std::fs::read(p.with_file_name("workspaces.json")).ok())
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        Self {
            sizes,
            fallback: sizes,
            roots,
            active_root: None,
            file,
            drag: None,
            height: Default::default(),
        }
    }
    pub(crate) fn roots(&self) -> impl Iterator<Item = &PathBuf> {
        self.roots.iter().map(|(p, _)| p)
    }
    // Other windows may have saved different folders since this window opened.
    fn refresh_roots(&mut self) -> std::io::Result<()> {
        if let Some(path) = &self.file {
            let file = path.with_file_name("workspaces.json");
            if file.try_exists()? {
                self.roots = serde_json::from_slice(&std::fs::read(file)?)?;
            }
        }
        Ok(())
    }
    pub(crate) fn switch(&mut self, root: PathBuf) -> std::io::Result<()> {
        if self.active_root.as_ref() == Some(&root) {
            return Ok(());
        }
        self.drag = None;
        let loaded = self.refresh_roots();
        self.sizes = self
            .roots
            .iter()
            .find(|(p, _)| p == &root)
            .map(|(_, s)| *s)
            .unwrap_or(self.fallback);
        self.active_root = Some(root);
        loaded?;
        self.persist_sizes()
    }
    fn save(&mut self) -> std::io::Result<()> {
        if self.active_root.is_some() {
            self.refresh_roots()?;
        }
        self.persist_sizes()
    }
    fn persist_sizes(&mut self) -> std::io::Result<()> {
        if let Some(root) = &self.active_root {
            self.roots.retain(|(p, _)| p != root);
            self.roots.insert(0, (root.clone(), self.sizes));
            self.roots.truncate(12);
        } else {
            self.fallback = self.sizes;
        }
        if let Some(path) = &self.file {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            if self.active_root.is_some() {
                document::save(
                    &path.with_file_name("workspaces.json"),
                    &serde_json::to_string(&self.roots)?,
                )?;
            } else {
                document::save(path, &serde_json::to_string(&self.sizes)?)?;
            }
        }
        Ok(())
    }
    fn set(&mut self, edge: Edge, value: f32) {
        match edge {
            Directory => self.sizes.directory = value,
            AiPanel => self.sizes.assistant = value,
            Horizontal => self.sizes.horizontal = value,
            Vertical => self.sizes.vertical = value,
        }
    }
    fn update_drag(&mut self, pos: Point<Pixels>) {
        let Some(d) = self.drag else { return };
        let delta = f32::from(if d.edge == Vertical {
            pos.y - d.origin.y
        } else {
            pos.x - d.origin.x
        });
        let value = match d.edge {
            Directory => (d.start + delta).clamp(DIRECTORY, d.limit),
            AiPanel => (d.start - delta).clamp(ASSISTANT, d.limit),
            _ => (d.start + delta / d.extent).clamp(d.min_ratio, 1. - d.min_ratio),
        };
        self.set(d.edge, value);
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Geometry {
    pub left: f32,
    pub right: f32,
    pub split: Option<Edge>,
    pub ratio: f32,
    pub page_width: f32,
    available: f32,
    min_ratio: f32,
    side_budget: f32,
}

impl Sizes {
    fn fit(self, width: f32, height: f32, dir: bool, ai: bool, split: Option<Edge>) -> Geometry {
        let minimum = if split == Some(Horizontal) {
            460.
        } else {
            300.
        };
        let right = if ai {
            self.assistant
                .clamp(ASSISTANT, (width - minimum - GRIP).max(ASSISTANT))
                .min((width - 130. - GRIP).max(0.))
        } else {
            0.
        };
        let show_dir =
            dir && width >= minimum + DIRECTORY + GRIP + if ai { ASSISTANT + GRIP } else { 0. };
        let side_budget = width - minimum - GRIP * (u8::from(ai) + u8::from(show_dir)) as f32;
        let right = if show_dir {
            right.min(side_budget - DIRECTORY)
        } else {
            right
        };
        let left = if show_dir {
            self.directory
                .clamp(DIRECTORY, (side_budget - right).max(DIRECTORY))
        } else {
            0.
        };
        let center = (width
            - left
            - right
            - if left > 0. { GRIP } else { 0. }
            - if right > 0. { GRIP } else { 0. })
        .max(1.);
        let vertical = split == Some(Vertical);
        let available = ((if vertical { height } else { center }) - GRIP).max(1.);
        let min_ratio = ((if vertical { 130. } else { 220. }) / available).min(0.5);
        let ratio = (if vertical {
            self.vertical
        } else {
            self.horizontal
        })
        .clamp(min_ratio, 1. - min_ratio);
        let page_width = if split == Some(Horizontal) {
            available * ratio
        } else {
            center
        };
        Geometry {
            left,
            right,
            split,
            ratio,
            page_width,
            available,
            min_ratio,
            side_budget,
        }
    }
}
impl Editor {
    pub(crate) fn geometry(&self, w: &Window) -> Geometry {
        let size = w.viewport_size();
        let normal = !self.tools.writing.focus && !self.embedded;
        let width = f32::from(size.width)
            * if normal && self.reader.is_some() {
                1. - self.reader.as_ref().unwrap().ratio()
            } else {
                1.
            };
        let split = self
            .split
            .as_ref()
            .filter(|_| normal)
            .map(|p| if p.below { Vertical } else { Horizontal });
        let measured = self.panels.height.get();
        let height = if measured > 0. {
            measured
        } else {
            f32::from(size.height) - 80.
        };
        self.panels.sizes.fit(
            width,
            height,
            normal && self.visible,
            normal && self.right_visible(),
            split,
        )
    }
    pub(super) fn overlay_widths(&self, w: &Window) -> (f32, f32) {
        let max = (f32::from(w.viewport_size().width) - 28.).max(1.);
        (
            self.panels.sizes.directory.max(DIRECTORY).min(max),
            if self.right_visible() {
                self.panels.sizes.assistant.max(ASSISTANT).min(max)
            } else {
                0.
            },
        )
    }
    fn save_panels(&mut self, cx: &mut Context<Self>) {
        if self.panels.save().is_err() {
            self.message = "布局保存失败".into();
        }
        cx.notify();
    }
    pub(super) fn stop_panels(&mut self, cx: &mut Context<Self>) {
        if self.panels.drag.take().is_some() {
            self.save_panels(cx);
        }
    }
    pub(super) fn moving_panel(&self) -> Option<bool> {
        self.panels.drag.map(|d| d.edge == Vertical)
    }
    pub(super) fn panel_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        if self.panels.drag.is_none() {
            return false;
        }
        if e.pressed_button == Some(MouseButton::Left) {
            self.panels.update_drag(e.position);
            cx.notify();
        } else {
            self.stop_panels(cx);
        }
        true
    }
    fn start_panel(&mut self, edge: Edge, g: Geometry, origin: Point<Pixels>) {
        let (start, limit) = match edge {
            Directory => (g.left, (g.side_budget - g.right).max(DIRECTORY)),
            AiPanel => (g.right, (g.side_budget - g.left).max(ASSISTANT)),
            _ => (g.ratio, 1.),
        };
        self.panels.drag = Some(Drag {
            edge,
            origin,
            start,
            limit,
            extent: g.available,
            min_ratio: g.min_ratio,
        });
    }
    pub(super) fn grip(&self, edge: Edge, g: Geometry, cx: &mut Context<Self>) -> Div {
        let d = div()
            .flex_shrink_0()
            .bg(ink::paper())
            .hover(|s| s.bg(ink::accent()))
            .when(self.panels.drag.is_some_and(|d| d.edge == edge), |d| {
                d.bg(ink::accent())
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if e.click_count == 2 {
                        let def = Sizes::default();
                        s.panels.set(
                            edge,
                            match edge {
                                Directory => def.directory,
                                AiPanel => def.assistant,
                                _ => 0.5,
                            },
                        );
                        s.save_panels(cx);
                        return;
                    }
                    s.start_panel(edge, g, e.position);
                    cx.notify();
                }),
            );
        if edge == Vertical {
            d.h(px(GRIP)).w_full().cursor(CursorStyle::ResizeUpDown)
        } else {
            d.w(px(GRIP)).h_full().cursor_col_resize()
        }
    }
}
#[cfg(feature = "layout-test")]
pub(crate) fn smoke(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("note.md");
    std::fs::write(&file, "拖动测试").unwrap();
    editor.update(cx, |s, cx| {
        s.load(file, w, cx);
        s.visible = true;
        s.panels.file = Some(tmp.path().join("panels.json"));
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            for step in 0..9 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(450))
                    .await;
                cx.update(|w, cx| {
                    let bounds = editor.read(cx).sheet.bounds();
                    eprintln!("panels {step} {bounds:?}");
                    if step % 2 == 0 && step < 8 {
                        let mut start = point(bounds.left() - px(2.), bounds.top() + px(100.));
                        if step == 2 || step == 4 {
                            start.x = bounds.right() + px(2.);
                        }
                        if step == 6 {
                            start = point(bounds.left() + px(100.), bounds.bottom() + px(2.));
                        }
                        let end = match step {
                            2 => start - point(px(40.), px(0.)),
                            6 => start + point(px(0.), px(45.)),
                            _ => start + point(px(40.), px(0.)),
                        };
                        editor.update(cx, |s, cx| {
                            let edge = [Directory, AiPanel, Horizontal, Vertical][step / 2];
                            s.start_panel(edge, s.geometry(w), start);
                            assert!(s.panel_move(
                                &MouseMoveEvent {
                                    position: end,
                                    pressed_button: Some(MouseButton::Left),
                                    ..Default::default()
                                },
                                cx
                            ));
                            s.stop_panels(cx);
                        });
                        return;
                    }
                    editor.update(cx, |s, cx| {
                        assert!(s.panels.drag.is_none());
                        assert_eq!(Panels::load(s.panels.file.clone()).sizes, s.panels.sizes);
                        let g = s.geometry(w);
                        assert!((f32::from(bounds.size.width) - g.page_width).abs() < 3.);
                        match step {
                            1 => {
                                assert_eq!(g.left, DEFAULT_DIRECTORY + 40.);
                                s.visible = false;
                                s.toggle_ai(false, false, w, cx);
                            }
                            3 => {
                                assert_eq!(g.right, 378.);
                                s.toggle_ai(false, false, w, cx);
                                s.open_split(None, 0, w, cx);
                            }
                            5 => {
                                assert!(g.ratio > 0.52);
                                s.open_split(None, 1, w, cx);
                            }
                            7 => {
                                assert!(g.ratio > 0.53);
                                assert!(
                                    (f32::from(bounds.size.height) - g.available * g.ratio).abs()
                                        < 3.
                                );
                            }
                            _ => {}
                        }
                    });
                })
                .unwrap();
            }
            cx.update(|w, cx| {
                editor.update(cx, |s, cx| {
                    let a = tmp.path().join("a");
                    let b = tmp.path().join("b");
                    std::fs::create_dir(&a).unwrap();
                    std::fs::create_dir(&b).unwrap();
                    s.restore_doc("未保存🌱".into(), 0, w, cx);
                    s.open_folder(a.clone(), w, cx);
                    s.panels.sizes.directory = 371.;
                    s.panels.save().unwrap();
                    s.open_folder(b, w, cx);
                    assert_ne!(s.panels.sizes.directory, 371.);
                    s.open_folder(a, w, cx);
                    assert_eq!(s.panels.sizes.directory, 371.);
                    assert_eq!(s.snapshot(cx), "未保存🌱");
                    assert!(s.dirty);
                    assert_eq!(
                        std::fs::read_to_string(tmp.path().join("note.md")).unwrap(),
                        "拖动测试"
                    );
                })
            })
            .unwrap();
            drop(tmp);
            std::process::exit(0);
        })
        .detach();
}
#[cfg(test)]
mod tests {
    use super::{Edge, Panels, Sizes};
    #[test]
    fn remembers_workspace_sizes() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("panels.json");
        let mut p = Panels::load(Some(file.clone()));
        p.switch(tmp.path().join("first")).unwrap();
        p.sizes.directory = 398.;
        p.save().unwrap();
        p.switch(tmp.path().join("second")).unwrap();
        assert_eq!(p.sizes.directory, 220.);
        let mut q = Panels::load(Some(file));
        q.switch(tmp.path().join("first")).unwrap();
        assert_eq!(q.sizes.directory, 398.);
    }
    #[test]
    fn narrow_window_preserves_requested_sizes() {
        let sizes = Sizes {
            directory: 365.,
            assistant: 480.,
            vertical: 0.35,
            horizontal: 0.65,
        };
        let small = sizes.fit(700., 480., true, true, None);
        assert_eq!(small.left, 0.);
        assert!(small.page_width >= 300.);
        let large = sizes.fit(1700., 800., true, true, Some(Edge::Horizontal));
        assert_eq!((large.left, large.right, large.ratio), (365., 480., 0.65));
        assert_eq!(
            sizes
                .fit(1700., 800., true, true, Some(Edge::Vertical))
                .ratio,
            0.35
        );
    }
    #[test]
    fn damaged_layout_and_tiny_window() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("panels.json");
        std::fs::write(&file, "broken").unwrap();
        let mut p = Panels::load(Some(file.clone()));
        assert_eq!(p.sizes, Sizes::default());
        p.sizes.vertical = 0.75;
        p.save().unwrap();
        let loaded = Panels::load(Some(file));
        assert_eq!(loaded.sizes, p.sizes);
        let tiny = loaded
            .sizes
            .fit(230., 150., true, true, Some(Edge::Vertical));
        assert_eq!(tiny.ratio, 0.5);
        assert!(tiny.page_width >= 130.);
    }
}
