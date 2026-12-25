use super::*;
use gpui_component::theme::{Theme, ThemeMode};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};
use unicode_segmentation::UnicodeSegmentation;

const SCALES: [(&str, i32, i32, i32); 4] = [
    ("正文字号", 12, 32, 1),
    ("行距", 125, 230, 5),
    ("段间距", 0, 36, 2),
    ("正文宽度", 520, 1240, 40),
];
const ROLES: [&str; 3] = ["中文字体", "英文字体", "代码字体"];
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
enum Mode {
    #[default]
    System,
    Light,
    Dark,
}
impl Mode {
    fn resolve(self, system: WindowAppearance) -> ThemeMode {
        match self {
            Self::System => system.into(),
            Self::Light => ThemeMode::Light,
            Self::Dark => ThemeMode::Dark,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
enum Paper {
    #[default]
    Ivory,
    Mist,
    Classic,
}
impl Paper {
    fn color(self) -> Rgba {
        match self {
            Self::Ivory => ink::pair(0xfffcf4, 0x21201e),
            Self::Mist => ink::pair(0xf2f8f4, 0x192522),
            Self::Classic => ink::paper(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(super) struct Values {
    mode: Mode,
    paper: Paper,
    pub fonts: [String; 3],
    metrics: [i32; 4],
    pub shortcuts: std::collections::BTreeMap<String, String>,
}
impl Default for Values {
    fn default() -> Self {
        Self {
            mode: Mode::System,
            paper: Paper::default(),
            fonts: ["PingFang SC".into(), ".SystemUIFont".into(), "Menlo".into()],
            metrics: [17, 175, 12, 820],
            shortcuts: Default::default(),
        }
    }
}
impl Values {
    pub fn page_color(&self) -> Rgba {
        self.paper.color()
    }
    pub fn margin_color(&self) -> Rgba {
        if self.paper == Paper::Classic {
            ink::paper()
        } else {
            ink::pair(0xe9eeea, 0x121718)
        }
    }
    pub fn paragraph_color(&self) -> Rgba {
        match self.paper {
            Paper::Ivory => ink::pair(0xf5f2e7, 0x2b2a25),
            Paper::Mist => ink::pair(0xe6f1ea, 0x22332d),
            Paper::Classic => ink::current(),
        }
    }
    pub fn show_marker(&self) -> bool {
        self.paper != Paper::Classic
    }
    pub fn same_layout(&self, other: &Self) -> bool {
        self.metrics == other.metrics && self.fonts == other.fonts
    }
    fn clamp_metrics(&mut self) {
        for (i, (_, min, max, _)) in SCALES.iter().copied().enumerate() {
            self.metrics[i] = self.metrics[i].clamp(min, max);
        }
    }
    fn normalize(&mut self, names: &[String]) {
        self.clamp_metrics();
        let defaults = Self::default();
        for (i, f) in self.fonts.iter_mut().enumerate() {
            if !names.contains(f) {
                *f = defaults.fonts[i].clone();
            }
        }
    }
    fn save(&self, path: &Path) -> io::Result<()> {
        fs::create_dir_all(path.parent().unwrap())?;
        document::save(path, &serde_json::to_string_pretty(self)?)
    }
    pub fn width(&self) -> f32 {
        self.metrics[3] as f32
    }
    pub fn spacing(&self) -> f32 {
        self.metrics[2] as f32
    }
    pub fn size(&self) -> f32 {
        self.metrics[0] as f32
    }
    pub fn heading(&self, level: u8) -> f32 {
        (self.size()
            * match level {
                1 => 2.,
                2 => 1.48,
                3.. => 1.2,
                _ => 1.,
            })
        .round()
    }
    pub fn height(&self, level: u8) -> f32 {
        let body = (self.size() * self.metrics[1] as f32 / 100.).round();
        if level == 0 {
            body
        } else {
            body.max((self.heading(level) * 1.42).round())
        }
    }
    // Keep grapheme clusters intact, including combining marks and emoji.
    pub fn text(
        &self,
        text: String,
        marks: Vec<(Range<usize>, HighlightStyle)>,
        bold: bool,
        code: bool,
    ) -> StyledText {
        let runs = self.runs(&text, marks, bold, code);
        StyledText::new(text).with_runs(runs)
    }
    pub fn runs(
        &self,
        text: &str,
        marks: Vec<(Range<usize>, HighlightStyle)>,
        bold: bool,
        code: bool,
    ) -> Vec<TextRun> {
        let base = TextStyle {
            color: ink::text().into(),
            font_weight: if bold {
                FontWeight::BOLD
            } else {
                FontWeight::NORMAL
            },
            ..Default::default()
        };
        let mut runs = Vec::new();
        let mut add = |r: Range<usize>, highlight: HighlightStyle| {
            let mono = code || highlight.background_color == Some(ink::code().into());
            let mut style = base.clone().highlight(highlight);
            let mut last = None;
            let mut len = 0;
            for cluster in text[r].graphemes(true) {
                let c = cluster.chars().next().unwrap() as u32;
                let role = if mono {
                    2
                } else if matches!(c,0x2e80..=0x9fff|0xf900..=0xfaff|0xff00..=0xffef|0x20000..=0x323af)
                {
                    0
                } else {
                    1
                };
                if last != Some(role) {
                    if len > 0 {
                        runs.push(style.to_run(len));
                    }
                    style.font_family = self.fonts[role].clone().into();
                    last = Some(role);
                    len = 0;
                }
                len += cluster.len();
            }
            if len > 0 {
                runs.push(style.to_run(len));
            }
        };
        let mut start = 0;
        for (r, h) in marks {
            if r.start > start {
                add(start..r.start, Default::default());
            }
            start = r.end;
            add(r, h);
        }
        if start < text.len() {
            add(start..text.len(), Default::default());
        }
        runs
    }
}
pub(super) struct Settings {
    pub open: bool,
    pub values: Values,
    names: Vec<String>,
    file: Option<PathBuf>,
    picker: Option<usize>,
    keys_open: bool,
    recording: Option<usize>,
    key_notice: Option<String>,
    query: Entity<InputState>,
    focus: FocusHandle,
    error: Option<String>,
}
impl Settings {
    pub fn new(w: &mut Window, cx: &mut Context<Editor>) -> Self {
        let file = if cfg!(feature = "layout-test") {
            None
        } else {
            std::env::var_os("HOME").map(|home| {
                PathBuf::from(home).join("Library/Application Support/Inkstone/preferences.json")
            })
        };
        let mut values: Values = file
            .as_ref()
            .and_then(|p| fs::read(p).ok())
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        // Keep saved choices until the picker actually needs the full catalogue.
        values.clamp_metrics();
        for (name, default) in values.fonts.iter_mut().zip(Values::default().fonts) {
            if name.trim().is_empty() || name.contains('\0') {
                *name = default;
            }
        }
        let query = cx.new(|cx| InputState::new(w, cx).placeholder("搜索本机字体"));
        let editor = cx.weak_entity();
        cx.intercept_keystrokes(move |event, w, cx| {
            let Some(editor) = editor.upgrade() else {
                return;
            };
            let settings = &editor.read(cx).settings;
            if settings.recording.is_none() || !settings.focus.is_focused(w) {
                return;
            }
            cx.stop_propagation();
            w.prevent_default();
            editor.update(cx, |s, cx| s.record_key(&event.keystroke, w, cx));
        })
        .detach();
        cx.subscribe(&query, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        let s = Self {
            values,
            open: false,
            names: Vec::new(),
            file,
            picker: None,
            keys_open: false,
            recording: None,
            key_notice: None,
            query,
            focus: cx.focus_handle(),
            error: None,
        };
        s.apply_theme(w, cx);
        s
    }
    pub fn apply_theme(&self, w: &mut Window, cx: &mut App) {
        let mode = self.values.mode.resolve(w.appearance());
        ink::set_dark(mode.is_dark());
        Theme::change(mode, Some(w), cx);
    }
}
fn font_label(name: &str) -> &str {
    if name == ".SystemUIFont" {
        "系统字体"
    } else {
        name
    }
}
fn section(s: &'static str) -> Div {
    div()
        .mt_3()
        .mb_1()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ink::muted())
        .child(s)
}
fn row() -> Div {
    div().flex().items_center().justify_between().gap_2().py_1()
}
impl Editor {
    pub(super) fn toggle_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        self.settings.open = !self.settings.open;
        self.settings.picker = None;
        self.settings.keys_open = false;
        self.settings.recording = None;
        self.settings.key_notice = None;
        if self.settings.open {
            if self.settings.names.is_empty() {
                let mut names = cx.text_system().all_font_names();
                names.retain(|n| !n.starts_with('.') || n == ".SystemUIFont");
                names.sort_by_cached_key(|n| n.to_lowercase());
                self.settings.values.normalize(&names);
                self.settings.names = names;
            }
            w.focus(&self.settings.focus);
        } else if self.active.is_some() && self.live.is_none() {
            self.entry.update(cx, |field, cx| field.focus(w, cx));
        } else {
            w.focus(&self.focus);
        }
        cx.notify();
    }
    fn apply_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let s = &mut self.settings;
        s.values.normalize(&s.names);
        s.apply_theme(w, cx);
        s.error = s
            .file
            .as_ref()
            .and_then(|file| s.values.save(file).err())
            .map(|e| format!("设置未保存：{e}"));
        s.picker = None;
        w.focus(&s.focus);
        cx.notify();
    }
    fn record_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.settings.recording else {
            return;
        };
        if k.key == "escape" {
            self.settings.recording = None;
            self.settings.key_notice = None;
        } else {
            let key = shortcuts::chord(k);
            match shortcuts::validate(&key, i, &self.settings.values) {
                Err(e) => self.settings.key_notice = Some(e),
                Ok(()) => {
                    let binding = &shortcuts::KEYS[i];
                    self.settings
                        .values
                        .shortcuts
                        .insert(binding.id.into(), key);
                    self.settings.recording = None;
                    self.settings.key_notice = None;
                    self.apply_settings(w, cx);
                }
            }
        }
        cx.notify();
    }
    fn shortcut_panel(&self, cx: &mut Context<Self>) -> Div {
        let s = &self.settings;
        let mut list = div()
            .id("shortcut-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        for (i, b) in shortcuts::KEYS.iter().enumerate() {
            if let Some(label) = match b.id {
                "h1" => Some("标题与正文"),
                "bold" => Some("行内格式"),
                "quote" => Some("引用与列表"),
                _ => None,
            } {
                list = list.child(section(label));
            }
            let active = s.recording == Some(i);
            let key = b.key(&s.values);
            list = list.child(
                row().pr_2().child(b.label).child(
                    div()
                        .id(("shortcut", i))
                        .min_w(px(108.))
                        .py_1()
                        .px_2()
                        .text_center()
                        .rounded_md()
                        .cursor_pointer()
                        .bg(if active {
                            ink::active()
                        } else {
                            ink::sidebar()
                        })
                        .text_color(if active || key != b.default {
                            ink::accent()
                        } else {
                            ink::text()
                        })
                        .hover(|d| d.bg(ink::hover()))
                        .child(if active {
                            "请按组合键…".to_string()
                        } else {
                            shortcuts::display(key)
                        })
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.settings.recording = (!active).then_some(i);
                            s.settings.key_notice = None;
                            w.focus(&s.settings.focus);
                            cx.notify();
                        })),
                ),
            );
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(
                row()
                    .child(button("‹ 返回").on_click(cx.listener(|s, _, _, cx| {
                        s.settings.keys_open = false;
                        s.settings.recording = None;
                        s.settings.key_notice = None;
                        cx.notify();
                    })))
                    .child("编辑快捷键"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(ink::muted())
                    .child("点击右侧按键后录入新组合，Esc 取消。"),
            )
            .when_some(s.key_notice.clone().or_else(|| s.error.clone()), |d, e| {
                d.child(div().text_xs().text_color(ink::danger()).child(e))
            })
            .child(list)
            .child(
                row()
                    .child(
                        button("恢复默认快捷键").on_click(cx.listener(|s, _, w, cx| {
                            s.settings.values.shortcuts.clear();
                            s.settings.recording = None;
                            s.settings.key_notice = None;
                            s.apply_settings(w, cx);
                        })),
                    )
                    .child(div().text_xs().text_color(ink::muted()).child("即时生效")),
            )
    }
    fn font_list(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let s = &self.settings;
        let q = s.query.read(cx).value().to_lowercase();
        let mut list = div()
            .id(("font-list", i))
            .min_h_0()
            .flex_1()
            .overflow_y_scroll();
        let mut any = false;
        for (idx, name) in s.names.iter().enumerate() {
            if !font_label(name).to_lowercase().contains(q.trim()) {
                continue;
            }
            any = true;
            let selected = s.values.fonts[i] == *name;
            list = list.child(
                div()
                    .id(("font", idx))
                    .cursor_pointer()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .truncate()
                    .when(selected, |d| d.bg(ink::active()).text_color(ink::accent()))
                    .hover(|d| d.bg(ink::hover()))
                    .child(font_label(name).to_owned())
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.settings.values.fonts[i] = s.settings.names[idx].clone();
                        s.apply_settings(w, cx);
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .min_h_0()
            .flex_1()
            .child(
                row()
                    .child(button("‹ 返回").on_click(cx.listener(|s, _, w, cx| {
                        s.settings.picker = None;
                        w.focus(&s.settings.focus);
                        cx.notify();
                    })))
                    .child(ROLES[i]),
            )
            .child(Input::new(&s.query))
            .child(list.when(!any, |d| {
                d.child(
                    div()
                        .p_3()
                        .text_color(ink::muted())
                        .child("未找到匹配的字体"),
                )
            }))
    }

    pub(super) fn preferences_panel(&self, cx: &mut Context<Self>) -> Div {
        let s = &self.settings;
        let v = &s.values;
        let top = row()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("设置"),
            )
            .child(
                button("完成")
                    .bg(ink::active())
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_settings(w, cx))),
            );
        let pane = div()
            .absolute()
            .right_0()
            .top(px(TITLE_HEIGHT))
            .bottom_0()
            .w(px(344.))
            .occlude()
            .track_focus(&s.focus)
            .flex()
            .flex_col()
            .p_4()
            .text_sm()
            .bg(ink::paper())
            .text_color(ink::text())
            .border_l_1()
            .border_color(ink::line())
            .shadow_lg()
            .child(top);
        if let Some(i) = s.picker {
            return pane.child(self.font_list(i, cx));
        }
        if s.keys_open {
            return pane.child(self.shortcut_panel(cx));
        }
        let mut modes = div().flex().p_1().gap_1().rounded_lg().bg(ink::sidebar());
        for (label, mode) in [
            ("跟随系统", Mode::System),
            ("浅色", Mode::Light),
            ("深色", Mode::Dark),
        ] {
            modes = modes.child(
                button(label)
                    .flex_1()
                    .text_center()
                    .when(v.mode == mode, |d| {
                        d.bg(ink::active()).font_weight(FontWeight::SEMIBOLD)
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.settings.values.mode = mode;
                        s.apply_settings(w, cx);
                    })),
            );
        }
        let mut papers = div().flex().gap_2();
        for (label, paper) in [
            ("暖白", Paper::Ivory),
            ("雾绿", Paper::Mist),
            ("经典", Paper::Classic),
        ] {
            let selected = v.paper == paper;
            papers = papers.child(
                div()
                    .id(label)
                    .flex_1()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(paper.color())
                    .border_1()
                    .border_color(if selected { ink::accent() } else { ink::line() })
                    .text_center()
                    .text_color(if selected { ink::accent() } else { ink::text() })
                    .hover(|d| d.border_color(ink::accent()))
                    .child(label)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.settings.values.paper = paper;
                        s.apply_settings(w, cx);
                    })),
            );
        }
        let mut body = div()
            .id("preferences-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                row()
                    .child("编辑快捷键")
                    .child(button("自定义  ›").on_click(cx.listener(|s, _, w, cx| {
                        s.settings.keys_open = true;
                        w.focus(&s.settings.focus);
                        cx.notify();
                    }))),
            )
            .child(section("外观"))
            .child(modes)
            .child(section("写作背景"))
            .child(papers)
            .child(section("字体"))
            .child(
                div()
                    .rounded_lg()
                    .p_3()
                    .bg(v.page_color())
                    .text_size(px(v.size()))
                    .line_height(px(v.height(0)))
                    .child(v.text("墨页 · Inkstone".into(), vec![], false, false))
                    .child(
                        div()
                            .text_sm()
                            .font_family(v.fonts[2].clone())
                            .text_color(ink::accent())
                            .child("let page = 1;"),
                    ),
            );
        for (i, label) in ROLES.iter().enumerate() {
            body = body.child(
                row().child(*label).child(
                    div()
                        .id(("role", i))
                        .rounded_md()
                        .hover(|d| d.bg(ink::hover()))
                        .cursor_pointer()
                        .px_2()
                        .py_1()
                        .max_w(px(208.))
                        .truncate()
                        .text_color(ink::accent())
                        .child(format!("{}  ›", font_label(&v.fonts[i])))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.settings.picker = Some(i);
                            s.settings.query.update(cx, |q, cx| {
                                q.set_value("", w, cx);
                                q.focus(w, cx);
                            });
                            cx.notify();
                        })),
                ),
            );
        }
        body = body.child(section("排版"));
        for (i, (label, min, max, step)) in SCALES.iter().copied().enumerate() {
            let value = v.metrics[i];
            let stepper = |symbol: &'static str, delta: i32, cx: &mut Context<Self>| {
                button(symbol)
                    .bg(ink::sidebar())
                    .when(!(min..=max).contains(&(value + delta)), |d| d.opacity(0.4))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.settings.values.metrics[i] += delta;
                        s.apply_settings(w, cx);
                    }))
            };
            body = body.child(
                row().id(("setting", i)).child(label).child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(stepper("−", -step, cx))
                        .child(div().w(px(78.)).text_center().child(if i == 1 {
                            format!("{:.2} 倍", value as f32 / 100.)
                        } else {
                            format!("{value} px")
                        }))
                        .child(stepper("+", step, cx)),
                ),
            );
        }
        pane.child(
            body.child(
                row()
                    .mt_3()
                    .border_t_1()
                    .border_color(ink::line())
                    .pt_3()
                    .child(button("恢复默认值").on_click(cx.listener(|s, _, w, cx| {
                        s.settings.values = Values::default();
                        s.apply_settings(w, cx);
                    })))
                    .child(
                        div()
                            .text_xs()
                            .text_color(ink::muted())
                            .child("更改即时生效"),
                    ),
            ),
        )
        .when_some(s.error.clone(), |d, e| {
            d.child(div().text_color(ink::danger()).child(e))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Mode, Paper, ThemeMode, Values, WindowAppearance};
    #[test]
    fn paper_preserves_existing_typography() {
        let mut old: Values =
            serde_json::from_str(r#"{"mode":"Dark","metrics":[20,160,8,900]}"#).unwrap();
        assert_eq!(old.paper, Paper::Ivory);
        let layout = old.clone();
        old.paper = Paper::Mist;
        assert!(old.same_layout(&layout));
        assert_eq!(old.width(), 900.);
        assert_eq!(old.mode, Mode::Dark);
    }
    #[test]
    fn theme_selection() {
        assert_eq!(
            Mode::System.resolve(WindowAppearance::VibrantDark),
            ThemeMode::Dark
        );
        assert_eq!(
            Mode::Light.resolve(WindowAppearance::Dark),
            ThemeMode::Light
        );
        assert_eq!(Mode::Dark.resolve(WindowAppearance::Light), ThemeMode::Dark);
    }
    #[test]
    fn preferences_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("墨页/preferences.json");
        let mut v = Values::default();
        v.metrics = [999, 10, -3, 820];
        v.mode = Mode::Dark;
        v.paper = Paper::Mist;
        v.fonts[1] = "Missing".into();
        v.normalize(&[]);
        assert_eq!(v.fonts, Values::default().fonts);
        assert_eq!(v.metrics, [32, 125, 0, 820]);
        v.save(&file).unwrap();
        assert_eq!(
            serde_json::from_slice::<Values>(&std::fs::read(&file).unwrap()).unwrap(),
            v
        );
    }
}

#[cfg(feature = "layout-test")]
pub(super) fn smoke(editor: Entity<Editor>, w: &mut Window, cx: &mut App) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("prefs.json");
    let sample = "# 墨页 Inkstone\n\n中文 **bold** 和 `inline`。\n\n$$E=mc^2$$\n\n~~~rust\nlet x=1;\n~~~\n\n| Name | 日期 |\n|---|---|\n| A | 周一 |";
    editor.update(cx, |s, cx| {
        s.settings.file = Some(file.clone());
        assert!(s.settings.names.is_empty());
        s.doc = sample.into();
        s.saved = s.doc.clone();
        s.blocks = blocks(&s.doc);
        s.edit(1, false, w, cx);
    });
    w.to_async(cx)
        .spawn(async move |cx| {
            for i in 0..19 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(480))
                    .await;
                cx.update(|w, cx| {
                    if i == 0 || i == 6 {
                        w.dispatch_keystroke(Keystroke::parse("cmd-,").unwrap(), cx);
                    }
                    if i == 5 {
                        w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
                    }
                    if i >= 8 {
                        let key = [
                            "cmd-s",
                            "cmd-2",
                            "cmd-7",
                            "escape",
                            "cmd-1",
                            "cmd-7",
                            "cmd-2",
                            "cmd-0",
                            "cmd-shift-8",
                            "cmd-shift-8",
                            "cmd-z",
                        ][i - 8];
                        w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                    }
                    if i == 2 {
                        w.resize(size(px(640.), px(430.)));
                    }
                    editor.update(cx, |s, cx| {
                        eprintln!(
                            "settings {i} open={} dark={} fonts={}",
                            s.settings.open,
                            ink::dark(),
                            s.settings.names.len()
                        );
                        match i {
                            0 => assert!(s.settings.open),
                            1 => {
                                s.settings.values.mode = Mode::Dark;
                                s.settings.values.paper = Paper::Mist;
                                s.settings.values.metrics = [21, 190, 18, 720];
                                s.settings.values.fonts[1] = "Georgia".into();
                                s.apply_settings(w, cx);
                            }
                            2 => {
                                assert!(ink::dark());
                                assert_eq!(s.settings.values.height(0), 40.);
                                s.settings.picker = Some(0);
                                cx.notify();
                            }
                            3 => {
                                assert_eq!(
                                    s.settings.values,
                                    serde_json::from_slice::<Values>(&fs::read(&file).unwrap())
                                        .unwrap()
                                );
                                s.settings.values.mode = Mode::Light;
                                s.settings.values.paper = Paper::Classic;
                                s.apply_settings(w, cx);
                            }
                            4 => assert!(!ink::dark()),
                            5 => assert!(!s.settings.open),
                            6 => {
                                assert!(s.settings.open);
                                s.settings.values = Values::default();
                                s.apply_settings(w, cx);
                            }
                            7 => {
                                assert_eq!(s.snapshot(cx), sample);
                                assert!(!s.dirty);
                                s.settings.keys_open = true;
                                s.settings.recording = Some(0);
                                cx.notify();
                            }
                            8 | 9 => assert!(
                                s.settings.recording == Some(0) && s.settings.key_notice.is_some()
                            ),
                            10 => {
                                assert!(s.settings.recording.is_none());
                                let saved: Values =
                                    serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
                                assert_eq!(saved.shortcuts["h1"], "cmd-7");
                            }
                            11 | 12 | 15 | 17 => assert_eq!(s.snapshot(cx), sample),
                            13 => assert!(s.snapshot(cx).contains("\n# 中文")),
                            14 => assert!(s.snapshot(cx).contains("\n## 中文")),
                            16 | 18 => assert!(s.snapshot(cx).contains("\n- 中文")),
                            _ => unreachable!(),
                        }
                    })
                })
                .unwrap();
            }
            drop(dir);
            std::process::exit(0)
        })
        .detach();
}
