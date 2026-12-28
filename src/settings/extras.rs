use super::panel::section;
use super::*;
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tool {
    Plugins,
    Theme,
    Git,
    Dav,
    Monitor,
}
use Tool::*;
pub(super) const TOOLS: [Tool; 5] = [Plugins, Theme, Git, Dav, Monitor];
impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Plugins => "插件管理",
            Theme => "自定义主题",
            Git => "Git 版本管理",
            Dav => "WebDAV 同步",
            Monitor => "性能监控",
        }
    }
}
#[derive(Default)]
pub(super) struct Extras {
    incoming: Option<Colors>,
    pub window: Option<AnyWindowHandle>,
    pub tool: Option<Tool>,
    pub fields: Vec<Entity<InputState>>,
    pub notice: String,
    pub plugins: Vec<plugins::Plugin>,
    pub report: String,
    pub busy: bool,
    pub generation: u64,
    pub compare: Option<dav::Comparison>,
    pub samples: Vec<u64>,
    pub peak: u64,
    pub root: Option<PathBuf>,
    pub target: Option<PathBuf>,
}
impl Extras {
    pub fn value(&self, i: usize, cx: &App) -> String {
        self.fields[i].read(cx).value().to_string()
    }
    pub fn field(&self, i: usize) -> Div {
        div()
            .w_full()
            .min_w_0()
            .child(Input::new(&self.fields[i]).w_full())
    }
}
impl Editor {
    pub(super) fn close_extra(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let e = &mut self.settings.extras;
        if e.tool == Some(Dav)
            && let Some(p) = e.fields.get(2)
        {
            p.update(cx, |v, cx| v.set_value("", w, cx));
        }
        *e = Extras {
            generation: e.generation.wrapping_add(1),
            ..Default::default()
        };
        w.focus(&self.settings.focus);
        cx.notify();
    }
    pub(super) fn open_extra(&mut self, tool: Tool, w: &mut Window, cx: &mut Context<Self>) {
        self.close_extra(w, cx);
        let root = self.tree.as_ref().map(|t| t.root.clone());
        let target = self.path.clone();
        let e = &mut self.settings.extras;
        e.window = Some(self.settings.main);
        e.tool = Some(tool);
        e.root = root;
        e.target = target;
        let mut input = |label: &'static str, value: String, secret: bool| {
            e.fields.push(cx.new(|cx| {
                InputState::new(w, cx)
                    .placeholder(label)
                    .masked(secret)
                    .default_value(value)
            }));
        };
        match tool {
            Theme => {
                let values = self.settings.values.palettes[usize::from(ink::dark())].unwrap_or(
                    if ink::dark() {
                        [0x191d20, 0xe5eae7, 0x8cdcc1]
                    } else {
                        [0xfcfcfa, 0x23332f, 0x14644f]
                    },
                );
                for v in values {
                    input("#RRGGBB", format!("#{v:06X}"), false);
                }
            }
            Git => {
                input("本地提交说明", String::new(), false);
                self.git_run(git::Op::Status, cx);
            }
            Dav => {
                input("https://服务地址/已有目录/", String::new(), false);
                input("用户名", String::new(), false);
                input("应用专用密码（仅本次）", String::new(), true);
                let name = self
                    .path
                    .as_ref()
                    .and_then(|p| {
                        self.tree
                            .as_ref()
                            .and_then(|t| p.strip_prefix(&t.root).ok())
                    })
                    .and_then(Path::to_str)
                    .map(platform::relative_name)
                    .unwrap_or_default();
                input("相对路径，例如 笔记.md", name, false);
            }
            Plugins => self.reload_plugins(cx),
            Monitor => self.monitor(cx),
        }
        cx.notify();
    }
    pub(super) fn extra_panel(&self, tool: Tool, cx: &mut Context<Self>) -> Div {
        let e = &self.settings.extras;
        let body = match tool {
            Theme => self.palette_panel(cx),
            Plugins => self.plugin_panel(cx),
            Git => self.git_panel(cx),
            Dav => self.dav_panel(cx),
            Monitor => self.monitor_panel(),
        };
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .flex_1()
            .gap_2()
            .when(!e.notice.is_empty(), |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(ink::accent())
                        .child(e.notice.clone()),
                )
            })
            .when_some(self.settings.error.clone(), |d, m| d.child(m))
            .child(
                div()
                    .id("extra-scroll")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .child(body),
            )
    }
    fn import_colors(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let generation = self.settings.extras.generation;
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(crate::locale::tr("导入主题").into()),
        });
        cx.spawn_in(w, async move |editor, cx| {
            let Ok(Ok(Some(paths))) = pick.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move {
                    use std::io::Read;
                    if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= 16384) {
                        return Err("请选择不超过 16 KiB 的主题文件");
                    }
                    let mut data = Vec::new();
                    fs::File::open(path)
                        .and_then(|f| f.take(16385).read_to_end(&mut data))
                        .map_err(|_| "无法读取主题")?;
                    decode_theme(&data)
                })
                .await;
            let _ = editor.update(cx, |s, cx| {
                let e = &mut s.settings.extras;
                if e.generation != generation {
                    return;
                }
                e.incoming = result.as_ref().ok().copied();
                e.notice = result
                    .err()
                    .unwrap_or("配色校验通过，确认后将更新文件中包含的模式")
                    .into();
                cx.notify();
            });
        })
        .detach();
    }
    fn export_colors(&mut self, cx: &mut Context<Self>) {
        let generation = self.settings.extras.generation;
        let mut colors = self.settings.values.palettes;
        match palette(
            std::array::from_fn(|i| self.settings.extras.value(i, cx)),
            ink::dark(),
        ) {
            Ok(v) => colors[usize::from(ink::dark())] = Some(v),
            Err(m) => {
                self.settings.extras.notice = m.into();
                cx.notify();
                return;
            }
        }
        let pick = cx.prompt_for_new_path(Path::new("."), Some("Moyink.theme.json"));
        cx.spawn(async move |editor, cx| {
            let Ok(Ok(Some(path))) = pick.await else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move {
                    let text = encode_theme(colors).map_err(|e| e.to_string())?;
                    versions::save(&path, &text, None).map_err(|e| e.to_string())
                })
                .await;
            let _ = editor.update(cx, |s, cx| {
                if s.settings.extras.generation == generation {
                    s.settings.extras.notice = result
                        .err()
                        .unwrap_or_else(|| "已导出配色文件，可直接分享".into());
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn palette_panel(&self, cx: &mut Context<Self>) -> Div {
        let e = &self.settings.extras;
        let mut d = stack().child(crate::locale::tr(if ink::dark() {
            "编辑深色模式 · HEX 色值"
        } else {
            "编辑浅色模式 · HEX 色值"
        }));
        d = d.child(
            div()
                .flex()
                .gap_2()
                .child(
                    button("导入主题").on_click(cx.listener(|s, _, w, cx| s.import_colors(w, cx))),
                )
                .child(button("导出主题").on_click(cx.listener(|s, _, _, cx| s.export_colors(cx)))),
        );
        if let Some(colors) = e.incoming {
            for (name, p) in ["浅色", "深色"].into_iter().zip(colors) {
                if let Some([bg, fg, accent]) = p {
                    d = d.child(
                        div()
                            .rounded_md()
                            .bg(rgb(bg))
                            .p_2()
                            .text_color(rgb(fg))
                            .child(crate::locale::tr(name))
                            .child(div().text_color(rgb(accent)).child("Moyink")),
                    );
                }
            }
            return d
                .child(button("确认导入").on_click(cx.listener(move |s, _, w, cx| {
                    if s.settings.extras.incoming != Some(colors) {
                        return;
                    }
                    s.settings.values.import_palettes(colors);
                    s.layout_cache.invalidate_from(0);
                    s.apply_settings(w, cx);
                    s.open_extra(Theme, w, cx);
                })))
                .child(button("取消").on_click(cx.listener(|s, _, _, cx| {
                    s.settings.extras.incoming = None;
                    s.settings.extras.notice.clear();
                    cx.notify();
                })));
        }
        for (i, title) in ["纸张与面板", "正文", "强调色"].into_iter().enumerate() {
            d = d.child(section(title)).child(e.field(i));
        }
        d.child(
            div()
                .bg(self.settings.values.page_color())
                .rounded_md()
                .p_3()
                .child(crate::locale::tr("墨页 · 文字预览"))
                .child(
                    div()
                        .text_color(ink::accent())
                        .child(crate::locale::tr("链接与强调")),
                ),
        )
        .child(
            button("应用并保存")
                .bg(ink::active())
                .on_click(cx.listener(|s, _, w, cx| {
                    let e = &s.settings.extras;
                    let values = std::array::from_fn(|i| e.value(i, cx));
                    match palette(values, ink::dark()) {
                        Ok(p) => {
                            s.settings.values.custom_enabled[usize::from(ink::dark())] = true;
                            s.settings.values.palettes[usize::from(ink::dark())] = Some(p);
                            s.layout_cache.invalidate_from(0);
                            s.apply_settings(w, cx);
                            s.settings.extras.notice = "主题已应用".into();
                        }
                        Err(m) => s.settings.extras.notice = m.into(),
                    }
                    cx.notify();
                })),
        )
        .child(
            button("恢复本模式默认配色").on_click(cx.listener(|s, _, w, cx| {
                s.settings.values.palettes[usize::from(ink::dark())] = None;
                s.layout_cache.invalidate_from(0);
                s.apply_settings(w, cx);
                s.open_extra(Theme, w, cx);
            })),
        )
    }
}
pub(super) fn stack() -> Div {
    div().w_full().min_w_0().flex().flex_col().gap_2()
}
pub(super) fn luminance(n: u32) -> f64 {
    let channel = |shift: u32| {
        let v = ((n >> shift) & 255) as f64 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    channel(16) * 0.2126 + channel(8) * 0.7152 + channel(0) * 0.0722
}
fn palette(values: [String; 3], dark: bool) -> Result<[u32; 3], &'static str> {
    let mut out = [0; 3];
    for (v, dest) in values.iter().zip(&mut out) {
        let h = v.trim().trim_start_matches('#');
        if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("请输入六位颜色，例如 #14644F");
        }
        *dest = u32::from_str_radix(h, 16).map_err(|_| "颜色无效")?;
    }
    let bg = luminance(out[0]);
    if (dark && bg > 0.15) || (!dark && bg < 0.55) {
        return Err("背景明暗不适合当前模式，请先切换外观");
    }
    for (c, min) in [(out[1], 4.5), (out[2], 3.)] {
        let fg = luminance(c);
        if (bg.max(fg) + 0.05) / (bg.min(fg) + 0.05) < min {
            return Err("对比度不足，请调整文字或强调色");
        }
    }
    Ok(out)
}
impl Values {
    fn import_palettes(&mut self, colors: Colors) {
        for (i, p) in colors.into_iter().enumerate() {
            if p.is_some() {
                self.palettes[i] = p;
                self.custom_enabled[i] = true;
            }
        }
    }
}
type Colors = [Option<[u32; 3]>; 2];
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SharedTheme {
    version: u8,
    palettes: Colors,
}
fn encode_theme(palettes: Colors) -> serde_json::Result<String> {
    serde_json::to_string_pretty(&SharedTheme {
        version: 1,
        palettes,
    })
}
fn decode_theme(text: &[u8]) -> Result<Colors, &'static str> {
    let t: SharedTheme = serde_json::from_slice(text).map_err(|_| "主题格式无效")?;
    if t.version != 1 || t.palettes == [None, None] {
        return Err("主题版本不支持或配色为空");
    }
    for (i, p) in t.palettes.iter().enumerate() {
        if let Some(colors) = p {
            palette(colors.map(|c| format!("{c:06X}")), i == 1)?;
        }
    }
    Ok(t.palettes)
}
#[cfg(test)]
mod tests {
    use super::palette;
    #[test]
    fn import_preserves_disabled_mode() {
        let mut v: super::Values = serde_json::from_str(r#"{"custom_enabled":false}"#).unwrap();
        v.palettes[0] = Some([0xffffff, 0, 0]);
        v.import_palettes([None, Some([0, 0xffffff, 0xffffff])]);
        assert_eq!(v.custom_enabled, [false, true]);
        assert_eq!(v.palettes[0], Some([0xffffff, 0, 0]));
    }
    #[test]
    fn share_colors_only() {
        let colors = [Some([0xffffff, 0x111111, 0x14644f]), None];
        let bytes = super::encode_theme(colors).unwrap().into_bytes();
        assert_eq!(super::decode_theme(&bytes).unwrap(), colors);
        assert!(
            super::decode_theme(br#"{"version":1,"palettes":[null,null],"wallpaper":"/private"}"#)
                .is_err()
        );
        assert!(super::decode_theme(br#"{"version":1,"palettes":[[0,0,0],null]}"#).is_err());
    }
    #[test]
    fn colors() {
        assert!(palette(["#ffffff", "111111", "14644F"].map(String::from), false).is_ok());
        assert!(palette(["ffffff", "eeeeee", "14644F"].map(String::from), false).is_err());
        assert!(palette(["000000", "ffffff", "abc"].map(String::from), true).is_err());
    }
}
