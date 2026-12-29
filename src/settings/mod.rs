mod background;
mod dav;
#[cfg(feature = "layout-test")]
pub(crate) use background::smoke as background_smoke;
mod extras;
mod git;
mod monitor;
mod plugins;
pub(crate) use monitor::{Timing, first_frame, start_clock};
mod panel;
mod publishing;
mod search;
pub(crate) fn command_pages() -> impl Iterator<Item = &'static str> {
    search::destinations().map(|(cat, tool)| tool.map(extras::Tool::name).unwrap_or(cat.label()))
}
impl Editor {
    pub(crate) fn show_command_page(
        &mut self,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((cat, tool)) = search::destinations().nth(index) else {
            return;
        };
        self.toggle_settings(w, cx);
        let editor = cx.weak_entity();
        cx.defer(move |cx| {
            if let Some(handle) = editor.upgrade().and_then(|e| e.read(cx).settings.window) {
                let _ = handle.update(cx, |_, win, cx| {
                    let _ = editor.update(cx, |s, cx| {
                        if s.settings.category != cat || s.settings.extras.tool != tool {
                            s.select_settings(cat, tool, win, cx);
                        }
                    });
                });
            }
        });
    }
}
mod format_bar;
pub(crate) mod shortcuts;
pub(crate) mod title;
mod window;
mod writing;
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
    White,
    Night,
}
impl Paper {
    fn color(self) -> Rgba {
        match self {
            Self::Ivory => ink::pair(0xfffcf4, 0x21201e),
            Self::Mist => ink::pair(0xf2f8f4, 0x192522),
            Self::Classic => ink::paper(),
            Self::White => rgb(0xffffff),
            Self::Night => rgb(0x191d20),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(super) struct Values {
    language: crate::locale::Language,
    wallpaper: Option<PathBuf>,
    wallpaper_opacity: i32,
    publishing: export::Options,
    custom_style: Option<publishing::Style>,
    palettes: [Option<[u32; 3]>; 2],
    disabled: Vec<String>,
    mode: Mode,
    paper: Paper,
    pub zoom: i32,
    pub dim: i32,
    pub line_position: i32,
    pub paragraph_focus: bool,
    #[serde(deserialize_with = "read_enabled")]
    custom_enabled: [bool; 2],
    pub fonts: [String; 3],
    metrics: [i32; 4],
    pub toolbar: bool,
    pub format_enabled: bool,
    pub format_actions: Vec<(String, bool)>,
    title_actions: Vec<(title::TitleAction, bool)>,
    pub updates: bool,
    pub auto_download: bool,
    pub shortcuts: std::collections::BTreeMap<String, String>,
}
fn read_enabled<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[bool; 2], D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Enabled {
        Legacy(bool),
        Modes([bool; 2]),
    }
    Ok(match Enabled::deserialize(d)? {
        Enabled::Legacy(v) => [v; 2],
        Enabled::Modes(v) => v,
    })
}
impl Default for Values {
    fn default() -> Self {
        Self {
            language: Default::default(),
            publishing: Default::default(),
            wallpaper: None,
            wallpaper_opacity: 10,
            custom_style: None,
            palettes: Default::default(),
            disabled: vec![],
            mode: Mode::System,
            paper: Paper::default(),
            zoom: 100,
            dim: 52,
            line_position: 50,
            paragraph_focus: false,
            custom_enabled: [true; 2],
            fonts: if cfg!(windows) {
                ["Microsoft YaHei UI", "Segoe UI", "Consolas"]
            } else if cfg!(target_os = "linux") {
                ["Noto Sans CJK SC", "DejaVu Sans", "DejaVu Sans Mono"]
            } else {
                ["PingFang SC", ".SystemUIFont", "Menlo"]
            }
            .map(String::from),
            metrics: [17, 175, 12, 820],
            toolbar: true,
            format_enabled: true,
            format_actions: format_bar::defaults(),
            title_actions: title::defaults(),
            updates: true,
            auto_download: false,
            shortcuts: Default::default(),
        }
    }
}
impl Values {
    pub fn page_color(&self) -> Rgba {
        ink::custom()
            .map(|p| rgb(p[0]))
            .unwrap_or_else(|| self.paper.color())
    }
    pub fn textured(&self) -> bool {
        ink::custom().is_none() && matches!(self.paper, Paper::Ivory | Paper::Mist)
    }
    pub fn margin_color(&self) -> Rgba {
        if ink::custom().is_some() {
            return ink::sidebar();
        }
        self.page_color()
    }
    pub fn paragraph_color(&self) -> Rgba {
        if ink::custom().is_some() {
            return ink::current();
        }
        match self.paper {
            Paper::Ivory => ink::pair(0xf5f2e7, 0x2b2a25),
            Paper::Mist => ink::pair(0xe6f1ea, 0x22332d),
            Paper::Classic | Paper::White | Paper::Night => ink::current(),
        }
    }
    pub fn show_marker(&self) -> bool {
        self.paper != Paper::Classic
    }
    pub fn same_layout(&self, other: &Self) -> bool {
        self.zoom == other.zoom && self.metrics == other.metrics && self.fonts == other.fonts
    }
    fn clamp_metrics(&mut self) {
        self.wallpaper_opacity = self.wallpaper_opacity.clamp(0, 25);
        self.publishing.paper %= export::PAPERS.len();
        self.publishing.template %= export::TEMPLATES.len();
        self.publishing.margins = self.publishing.margins.map(|m| m.clamp(15, 45));
        self.zoom = self.zoom.clamp(60, 200);
        self.dim = self.dim.clamp(10, 85);
        self.line_position = self.line_position.clamp(35, 65);
        for (i, (_, min, max, _)) in SCALES.iter().copied().enumerate() {
            self.metrics[i] = self.metrics[i].clamp(min, max);
        }
    }
    fn normalize(&mut self, names: &[String]) {
        self.clamp_metrics();
        let defaults = Self::default();
        for (i, f) in self.fonts.iter_mut().enumerate() {
            if !names.contains(f) {
                let candidates: &[&str] = match i {
                    0 => &[
                        "Microsoft YaHei UI",
                        "PingFang SC",
                        "Noto Sans CJK SC",
                        "Source Han Sans SC",
                        "WenQuanYi Micro Hei",
                        "SimSun",
                    ],
                    1 => &[
                        "Segoe UI",
                        ".SystemUIFont",
                        "Noto Sans",
                        "DejaVu Sans",
                        "Liberation Sans",
                    ],
                    _ => &[
                        "Consolas",
                        "Menlo",
                        "Cascadia Mono",
                        "DejaVu Sans Mono",
                        "Liberation Mono",
                    ],
                };
                *f = std::iter::once(defaults.fonts[i].as_str())
                    .chain(candidates.iter().copied())
                    .find_map(|c| names.iter().find(|n| n.eq_ignore_ascii_case(c)))
                    .or_else(|| names.first())
                    .unwrap_or(&defaults.fonts[i])
                    .clone();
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
    pub fn block_gap(&self, level: u8, next: u8) -> f32 {
        let gap = self.spacing();
        if level > 0 {
            (gap * 0.5).round()
        } else if next > 0 {
            (gap * 1.5).round()
        } else {
            gap
        }
    }
    pub fn size(&self) -> f32 {
        self.metrics[0] as f32 * self.zoom as f32 / 100.
    }
    pub fn heading(&self, level: u8) -> f32 {
        (self.size()
            * match level {
                1 => 1.9,
                2 => 1.52,
                3 => 1.28,
                4 => 1.15,
                5 => 1.06,
                _ => 1.,
            })
        .round()
    }
    pub fn height(&self, level: u8) -> f32 {
        let body = (self.size() * self.metrics[1] as f32 / 100.).round();
        if level == 0 {
            body
        } else {
            body.max((self.heading(level) * 1.34).round())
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
    diagnostics: Option<String>,
    pub(crate) guide: Option<usize>,
    background: background::Background,
    running: bool,
    page_text: [Entity<InputState>; 2],
    extras: extras::Extras,
    pub window: Option<AnyWindowHandle>,
    main: AnyWindowHandle,
    search: Entity<InputState>,
    category: window::Category,
    pub values: Values,
    names: Vec<String>,
    file: Option<PathBuf>,
    picker: Option<usize>,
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
            platform::data_path("preferences.json")
        };
        let mut values: Values = file
            .as_ref()
            .and_then(|p| fs::read(p).ok())
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        values.normalize_bar();
        values.language.activate(cx);
        // Keep saved choices until the picker actually needs the full catalogue.
        let mut seen = Vec::new();
        values.title_actions.retain(|(a, _)| {
            if seen.contains(a) {
                false
            } else {
                seen.push(*a);
                true
            }
        });
        values.title_actions.extend(
            title::defaults()
                .into_iter()
                .filter(|(a, _)| !seen.contains(a)),
        );
        values.clamp_metrics();
        let reset = shortcuts::chord(&Keystroke::parse("secondary-0").unwrap());
        values.shortcuts.retain(|_, key| key != &reset);
        for (name, default) in values.fonts.iter_mut().zip(Values::default().fonts) {
            if name.trim().is_empty() || name.contains('\0') {
                *name = default;
            }
        }
        #[cfg(not(target_os = "macos"))]
        let names = {
            let mut names = cx.text_system().all_font_names();
            names.retain(|n| !n.starts_with('.'));
            names.sort_by_cached_key(|n| n.to_lowercase());
            values.normalize(&names);
            names
        };
        let query =
            cx.new(|cx| InputState::new(w, cx).placeholder(crate::locale::tr("搜索本机字体")));
        let editor = cx.weak_entity();
        cx.intercept_keystrokes(move |event, w, cx| {
            let Some(editor) = editor.upgrade() else {
                return;
            };
            let settings = &editor.read(cx).settings;
            if event.keystroke.key == "enter"
                && settings.window == Some(w.window_handle())
                && settings.search.read(cx).focus_handle(cx).is_focused(w)
            {
                let field = settings.search.clone();
                if field.update(cx, |v, cx| v.marked_text_range(w, cx).is_some()) {
                    return;
                }
                cx.stop_propagation();
                w.prevent_default();
                let q = editor.read(cx).settings.filter(cx);
                if !q.is_empty()
                    && let Some((cat, tool)) =
                        search::destinations().find(|&(c, t)| search::hit(c, t, &q).is_some())
                {
                    editor.update(cx, |s, cx| {
                        if cat != s.settings.category || tool != s.settings.extras.tool {
                            s.select_settings(cat, tool, w, cx);
                        }
                        w.focus(&s.settings.focus);
                    });
                }
                return;
            }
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
            diagnostics: None,
            guide: None,
            background: Default::default(),
            extras: Default::default(),
            running: false,
            page_text: [
                ("页眉（可选）", values.publishing.header.clone()),
                ("页脚（可选）", values.publishing.footer.clone()),
            ]
            .map(|(hint, text)| {
                cx.new(|cx| InputState::new(w, cx).placeholder(hint).default_value(text))
            }),
            values,
            window: None,
            main: w.window_handle(),
            search: cx.new(|cx| InputState::new(w, cx).placeholder(crate::locale::tr("搜索设置…"))),
            category: Default::default(),
            #[cfg(target_os = "macos")]
            names: Vec::new(),
            #[cfg(not(target_os = "macos"))]
            names,
            file,
            picker: None,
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
        ink::set_custom(if self.values.custom_enabled[usize::from(mode.is_dark())] {
            self.values.palettes[usize::from(mode.is_dark())]
        } else {
            None
        });
        Theme::change(mode, Some(w), cx);
        // Source mode and split editors use the multiline input's own scroll handle.
        Theme::global_mut(cx).scrollbar_show = gpui_component::scroll::ScrollbarShow::Always;
        #[cfg(not(target_os = "macos"))]
        {
            let theme = Theme::global_mut(cx);
            theme.font_family = self.values.fonts[1].clone().into();
            theme.mono_font_family = self.values.fonts[2].clone().into();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{Mode, Paper, ThemeMode, Values, WindowAppearance};
    #[test]
    fn writing_preferences_roundtrip() {
        let mut v: Values = serde_json::from_str("{}").unwrap();
        assert_eq!(v.zoom, 100);
        let old = v.clone();
        v.zoom = 150;
        v.paragraph_focus = true;
        v.dim = 999;
        v.line_position = 5;
        v.clamp_metrics();
        assert_eq!((v.size(), v.dim, v.line_position), (25.5, 85, 35));
        assert!(!v.same_layout(&old));
        assert_eq!(
            v,
            serde_json::from_str(&serde_json::to_string(&v).unwrap()).unwrap()
        );
    }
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
    fn heading_rhythm_respects_body_metrics() {
        let mut v = Values::default();
        assert!((1..6).all(|level| v.heading(level) > v.heading(level + 1)));
        assert!(v.block_gap(0, 2) > v.spacing());
        assert!(v.block_gap(2, 0) < v.spacing());
        v.metrics = [20, 160, 0, 900];
        assert_eq!(v.height(0), 32.);
        assert_eq!(v.block_gap(0, 1), 0.);
        v.paper = Paper::White;
        assert!(!v.textured());
    }
    #[test]
    fn resolve_missing_fonts_by_role() {
        let mut prefs = Values::default();
        prefs.fonts = ["missing".into(), "User Font".into(), "missing".into()];
        prefs.normalize(&[
            "User Font".into(),
            "Source Han Sans SC".into(),
            "Liberation Mono".into(),
        ]);
        assert_eq!(
            prefs.fonts,
            ["Source Han Sans SC", "User Font", "Liberation Mono"]
        );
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
    let sample = "# 墨页 Moyink\n\n中文 **bold** 和 `inline`。\n\n$$E=mc^2$$\n\n~~~rust\nlet x=1;\n~~~\n\n| Name | 日期 |\n|---|---|\n| A | 周一 |";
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
            for i in 0..28 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(480))
                    .await;
                cx.update(|w, cx| {
                    if matches!(i, 0 | 6 | 19) {
                        w.dispatch_keystroke(Keystroke::parse("cmd-,").unwrap(), cx);
                        return;
                    }
                    let handle = editor.read(cx).settings.window;
                    if i == 1 {
                        assert!(handle != Some(w.window_handle()));
                        editor.update(cx, |s, cx| s.toggle_settings(w, cx));
                        assert!(handle == editor.read(cx).settings.window);
                    }
                    let check = |w: &mut Window, cx: &mut App| {
                        if i == 4 {
                            w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                        }
                        if i == 5 {
                            assert!(editor.read(cx).settings.category == window::Category::Buttons);
                            w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
                        }
                        if (8..19).contains(&i) {
                            let key = [
                                "cmd-s",
                                "cmd-2",
                                "cmd-7",
                                "escape",
                                "cmd-1",
                                "cmd-7",
                                "cmd-2",
                                "cmd-shift-0",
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
                                s.settings.window.is_some(),
                                ink::dark(),
                                s.settings.names.len()
                            );
                            match i {
                                1 => {
                                    s.select_settings(window::Category::Fonts, None, w, cx);
                                    s.settings.values.language = crate::locale::Language::English;
                                    s.settings.values.language.activate(cx);
                                    assert_eq!(crate::locale::tr("保存"), "Save");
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
                                    s.settings.values.language = crate::locale::Language::Chinese;
                                    s.settings.values.language.activate(cx);
                                    assert_eq!(crate::locale::tr("保存"), "保存");
                                    s.settings.values.mode = Mode::Light;
                                    s.settings.values.paper = Paper::Classic;
                                    s.apply_settings(w, cx);
                                    s.settings.search.update(cx, |v, cx| {
                                        v.set_value("工具栏", w, cx);
                                        v.focus(w, cx);
                                    });
                                }
                                4 => assert!(!ink::dark()),
                                5 => assert!(s.settings.window.is_none()),
                                7 => {
                                    s.settings.values = Values::default();
                                    s.apply_settings(w, cx);
                                    assert_eq!(s.snapshot(cx), sample);
                                    assert!(!s.dirty);
                                    s.select_settings(window::Category::Keys, None, w, cx);
                                    s.settings.recording = Some(0);
                                    cx.notify();
                                }
                                8 | 9 => assert!(
                                    s.settings.recording == Some(0)
                                        && s.settings.key_notice.is_some()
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
                                20 => {
                                    s.open_extra(extras::Tool::Theme, w, cx);
                                }
                                21 => {
                                    assert_eq!(s.settings.extras.fields.len(), 3);
                                    s.open_extra(extras::Tool::Dav, w, cx);
                                }
                                22 => {
                                    assert_eq!(s.settings.extras.fields.len(), 4);
                                    s.tree = None;
                                    s.open_extra(extras::Tool::Git, w, cx);
                                }
                                23 => {
                                    assert_eq!(s.settings.extras.fields.len(), 1);
                                    s.open_extra(extras::Tool::Monitor, w, cx);
                                }
                                24 => {
                                    assert!(!s.settings.extras.samples.is_empty());
                                    s.open_extra(extras::Tool::Plugins, w, cx);
                                }
                                25 => {
                                    assert!(!s.settings.extras.plugins.is_empty());
                                    s.check_preferences_draft(i, w, cx);
                                    s.select_settings(window::Category::Ai, None, w, cx);
                                }
                                26 => s.check_preferences_draft(i, w, cx),
                                27 => {
                                    s.toggle_settings(w, cx);
                                    assert!(s.settings.window.is_none());
                                    s.check_preferences_draft(i, w, cx);
                                }
                                _ => unreachable!(),
                            }
                        })
                    };
                    if matches!(i,1..=5|7..=11|20..=25|27) {
                        handle
                            .unwrap()
                            .update(cx, |_, win, cx| check(win, cx))
                            .unwrap();
                    } else {
                        check(w, cx);
                    }
                })
                .unwrap();
            }
            drop(dir);
            std::process::exit(0)
        })
        .detach();
}
