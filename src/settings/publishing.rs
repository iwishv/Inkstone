use super::panel::{row, section};
use super::*;
use crate::export::{Format, PAPERS, TEMPLATES};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub(super) struct Style {
    metrics: [i32; 4],
    fonts: [String; 3],
    mode: Mode,
    paper: Paper,
    palettes: [Option<[u32; 3]>; 2],
    custom_enabled: bool,
}
impl Style {
    fn current(v: &Values) -> Self {
        Self {
            metrics: v.metrics,
            fonts: v.fonts.clone(),
            mode: v.mode,
            paper: v.paper,
            palettes: v.palettes,
            custom_enabled: v.custom_enabled,
        }
    }
    fn restore(self, v: &mut Values) {
        v.metrics = self.metrics;
        v.fonts = self.fonts;
        v.mode = self.mode;
        v.paper = self.paper;
        v.palettes = self.palettes;
        v.custom_enabled = self.custom_enabled;
    }
}
impl Values {
    fn preset(&mut self, i: usize) {
        if i == 3 {
            if let Some(s) = self.custom_style.clone() {
                s.restore(self);
            }
            return;
        }
        if self.custom_style.is_none() {
            self.custom_style = Some(Style::current(self));
        }
        self.fonts = Values::default().fonts;
        self.custom_enabled = false;
        let plain = if self.mode == Mode::Light {
            Paper::White
        } else {
            Paper::Classic
        };
        (self.paper, self.metrics) = match i {
            0 => {
                self.fonts[0] = if cfg!(windows) {
                    "SimSun"
                } else if cfg!(target_os = "macos") {
                    "Songti SC"
                } else {
                    "Noto Serif CJK SC"
                }
                .into();
                self.fonts[1] = "Times New Roman".into();
                (plain, [18, 180, 10, 840])
            }
            1 => (Paper::Ivory, [19, 190, 18, 720]),
            _ => (plain, [16, 150, 16, 980]),
        };
    }
}
impl Editor {
    pub(super) fn save_page_text(&mut self, cx: &App) {
        let s = &mut self.settings;
        let p = &mut s.values.publishing;
        let [head, foot] = s
            .page_text
            .each_ref()
            .map(|f| f.read(cx).value().to_string());
        if p.header == head && p.footer == foot {
            return;
        }
        p.header = head;
        p.footer = foot;
        if let Some(file) = &s.file
            && let Err(e) = s.values.save(file)
        {
            self.message = format!("无法保存导出设置：{e}");
        }
    }
    pub(crate) fn export_note(&mut self, kind: Format, cx: &mut Context<Self>) {
        if self.settings.running
            || self.pending
            || self.live.as_ref().is_some_and(|l| l.marked.is_some())
        {
            self.message = "请等待当前操作或输入法结束".into();
            cx.notify();
            return;
        }
        self.save_page_text(cx);
        let opts = self.settings.values.publishing.clone();
        let note = self.path.clone();
        let source = self.snapshot(cx);
        let stem = note
            .as_deref()
            .and_then(Path::file_stem)
            .and_then(|s| s.to_str())
            .unwrap_or("未命名");
        let name = format!("{stem}.{}", kind.ext());
        let picker = cx.prompt_for_new_path(
            note.as_deref()
                .and_then(Path::parent)
                .unwrap_or(Path::new(".")),
            Some(&name),
        );
        self.settings.running = true;
        cx.notify();
        cx.spawn(async move |editor, cx| {
            let result = match picker.await {
                Ok(Ok(Some(mut target))) => {
                    if target.extension().is_none() {
                        target.set_extension(kind.ext());
                    }
                    let _ = editor.update(cx, |s, cx| {
                        s.message = "正在导出…".into();
                        cx.notify();
                    });
                    cx.background_executor()
                        .spawn(async move {
                            export::write(&source, note.as_deref(), &target, kind, &opts)
                                .map(|_| format!("已导出：{}", target.display()))
                                .unwrap_or_else(|e| format!("导出失败：{e}"))
                        })
                        .await
                }
                Ok(Err(e)) => format!("无法选择导出位置：{e}"),
                _ => "已取消导出".into(),
            };
            let _ = editor.update(cx, |s, cx| {
                s.settings.running = false;
                s.message = result;
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn publishing_panel(&self, cx: &mut Context<Self>) -> Div {
        let v = &self.settings.values;
        let opts = &v.publishing;
        let mut themes = row();
        for (i, label) in ["学术论文", "简约", "GitHub", "自定义"]
            .into_iter()
            .enumerate()
        {
            themes = themes.child(button(label).px_1().text_xs().on_click(cx.listener(
                move |s, _, w, cx| {
                    s.settings.values.preset(i);
                    s.layout_cache.invalidate_from(0);
                    s.apply_settings(w, cx);
                },
            )));
        }
        let mut formats = row();
        for (kind, label) in [
            (Format::Pdf, "PDF"),
            (Format::Word, "Word"),
            (Format::Tex, "LaTeX"),
        ] {
            formats = formats.child(
                button(label)
                    .flex_1()
                    .text_center()
                    .bg(ink::active())
                    .on_click(cx.listener(move |s, _, _, cx| s.export_note(kind, cx))),
            );
        }
        let mut panel =
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(section("编辑器排版"))
                .child(themes)
                .child(
                    button("保存当前字体、间距与配色为自定义")
                        .text_xs()
                        .on_click(cx.listener(|s, _, w, cx| {
                            let v = &mut s.settings.values;
                            v.custom_style = Some(Style::current(v));
                            s.apply_settings(w, cx);
                            s.message = "已保存自定义排版".into();
                        })),
                )
                .child(section(if self.settings.running {
                    "正在导出…"
                } else {
                    "导出当前笔记"
                }))
                .child(formats)
                .child(row().child("TeX 模板").child(
                    button(TEMPLATES[opts.template % 3]).on_click(cx.listener(|s, _, w, cx| {
                        let p = &mut s.settings.values.publishing;
                        p.template = (p.template % 3 + 1) % 3;
                        s.apply_settings(w, cx);
                    })),
                ))
                .child(
                    row()
                        .child("PDF 纸张")
                        .child(button(PAPERS[opts.paper % 4]).on_click(cx.listener(
                            |s, _, w, cx| {
                                let p = &mut s.settings.values.publishing;
                                p.paper = (p.paper % 4 + 1) % 4;
                                s.apply_settings(w, cx);
                            },
                        )))
                        .child(
                            button(if opts.numbers {
                                "页码：开"
                            } else {
                                "页码：关"
                            })
                            .on_click(cx.listener(|s, _, w, cx| {
                                let p = &mut s.settings.values.publishing;
                                p.numbers = !p.numbers;
                                s.apply_settings(w, cx);
                            })),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(ink::muted())
                        .child("PDF 页边距（毫米）"),
                );
        for i in [0usize, 2] {
            let mut line = row();
            for j in i..i + 2 {
                let adjust = |label: &'static str, delta: i32, cx: &mut Context<Self>| {
                    button(label)
                        .id(("margin", j * 2 + usize::from(delta > 0)))
                        .px_1()
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let m = &mut s.settings.values.publishing.margins[j];
                            *m = ((*m).clamp(15, 45) + delta).clamp(15, 45);
                            s.apply_settings(w, cx);
                        }))
                };
                line = line
                    .child(["上", "右", "下", "左"][j])
                    .child(adjust("−", -1, cx))
                    .child(opts.margins[j].to_string())
                    .child(adjust("+", 1, cx));
            }
            panel = panel.child(line);
        }
        panel
            .child(Input::new(&self.settings.page_text[0]))
            .child(Input::new(&self.settings.page_text[1]))
    }
}

#[cfg(test)]
mod tests {
    use super::Values;
    #[test]
    fn publishing_presets_preserve_saved_style() {
        let mut v = Values::default();
        v.metrics = [21, 170, 14, 800];
        v.publishing.header = "页眉".into();
        v.publishing.margins = [21, 22, 23, 24];
        for (i, expected) in [18, 19, 16].into_iter().enumerate() {
            v.preset(i);
            assert_eq!(v.size(), expected as f32);
        }
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("style.json");
        v.save(&path).unwrap();
        let mut restored: Values = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        restored.preset(3);
        assert_eq!(restored.metrics, [21, 170, 14, 800]);
        assert_eq!(restored.publishing, v.publishing);
    }
}
