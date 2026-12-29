use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plugin {
    name: String,
    template: String,
    #[serde(default)]
    transform: Transform,
    #[serde(skip)]
    id: String,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "lowercase")]
enum Transform {
    #[default]
    None,
    Upper,
    Lower,
    Trim,
    Quote,
}
impl Plugin {
    fn apply(&self, text: &str) -> String {
        let t = match self.transform {
            Transform::None => text.into(),
            Transform::Upper => text.to_uppercase(),
            Transform::Lower => text.to_lowercase(),
            Transform::Trim => text.trim().into(),
            Transform::Quote => text
                .lines()
                .map(|line| format!("> {line}"))
                .collect::<Vec<_>>()
                .join("\n"),
        };
        self.template.replace("{{selection}}", &t)
    }
}
fn directory() -> Result<PathBuf, String> {
    let root = platform::data_path("plugins").ok_or("找不到数据目录")?;
    platform::private_dir(&root).map_err(|e| e.to_string())?;
    Ok(root)
}
fn load(dir: &Path) -> Result<(Vec<Plugin>, usize), String> {
    let mut plugins = vec![];
    let mut ignored = 0;
    for entry in fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .take(256)
    {
        let path = entry.path();
        if !path.extension().is_some_and(|v| v == "json") {
            continue;
        }
        if !entry.file_type().is_ok_and(|f| f.is_file())
            || !entry.metadata().is_ok_and(|m| m.len() <= 16384)
        {
            ignored += 1;
            continue;
        }
        let Some(mut plugin) = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Plugin>(&b).ok())
        else {
            ignored += 1;
            continue;
        };
        if plugin.name.trim().is_empty()
            || plugin.name.chars().count() > 40
            || plugin.template.matches("{{selection}}").count() != 1
        {
            ignored += 1;
            continue;
        }
        plugin.id = entry.file_name().to_string_lossy().into_owned();
        plugins.push(plugin);
    }
    plugins.sort_by(|a, b| a.id.cmp(&b.id));
    Ok((plugins, ignored))
}
impl Editor {
    pub(super) fn reload_plugins(&mut self, cx: &mut Context<Self>) {
        let e = &mut self.settings.extras;
        let entries = if cfg!(feature = "layout-test") {
            Ok((vec![], 0))
        } else {
            directory().and_then(|root| load(&root))
        };
        match entries {
            Ok((mut list, ignored)) => {
                list.insert(
                    0,
                    Plugin {
                        id: "builtin.quote".into(),
                        name: "转为引用".into(),
                        template: "{{selection}}".into(),
                        transform: Transform::Quote,
                    },
                );
                e.notice = format!("已加载 {} 项 · 跳过 {ignored} 项", list.len());
                e.plugins = list;
            }
            Err(m) => e.notice = m,
        }
        cx.notify();
    }
    pub(super) fn plugin_panel(&self, cx: &mut Context<Self>) -> Div {
        let mut out = extras::stack()
            .child(crate::locale::tr(
                "先在正文选中文字，再执行命令。仅支持本地 JSON 模板，不执行脚本。",
            ))
            .child(
                panel::row()
                    .child(button("插件目录").on_click(cx.listener(
                        |s, _, _, cx| match directory() {
                            Ok(p) => cx.open_with_system(&p),
                            Err(m) => {
                                s.settings.extras.notice = m;
                                cx.notify();
                            }
                        },
                    )))
                    .child(
                        button("重新加载")
                            .on_click(cx.listener(|s, _, _, cx| s.reload_plugins(cx))),
                    ),
            );
        for (i, p) in self.settings.extras.plugins.iter().enumerate() {
            let off = self.settings.values.disabled.contains(&p.id);
            let id = p.id.clone();
            out = out.child(
                extras::stack()
                    .p_2()
                    .rounded_md()
                    .bg(ink::sidebar())
                    .child(p.name.clone())
                    .child(div().text_xs().text_color(ink::muted()).child(p.id.clone()))
                    .child(
                        panel::row()
                            .child(
                                button(if off { "启用" } else { "禁用" })
                                    .id(("enable-plugin", i))
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        let flags = &mut s.settings.values.disabled;
                                        if off {
                                            flags.retain(|v| v != &id);
                                        } else {
                                            flags.push(id.clone());
                                        }
                                        s.apply_settings(w, cx);
                                    })),
                            )
                            .when(!off, |d| {
                                d.child(button("应用到选区").id(("run-plugin", i)).on_click(
                                    cx.listener(move |s, _, w, cx| {
                                        let Some(r) = s.selection_range().filter(|r| {
                                            !r.is_empty()
                                                && !s.pending
                                                && s.live
                                                    .as_ref()
                                                    .is_none_or(|l| l.marked.is_none())
                                        }) else {
                                            s.settings.extras.notice = "请先选中正文".into();
                                            cx.notify();
                                            return;
                                        };
                                        let Some(plugin) = s.settings.extras.plugins.get(i) else {
                                            return;
                                        };
                                        let text = s.snapshot(cx);
                                        let next = plugin
                                            .apply(&text[r.clone()])
                                            .replace("\r\n", "\n")
                                            .replace('\n', s.newline);
                                        let buffer = s.buffer_id.clone();
                                        s.toggle_settings(w, cx);
                                        s.with_main(cx, move |s, w, cx| {
                                            if buffer.same(&s.buffer_id)
                                                && text == s.snapshot(cx)
                                                && !s.pending
                                            {
                                                s.splice_doc(r, &next, w, cx);
                                            }
                                        });
                                    }),
                                ))
                            }),
                    ),
            );
        }
        out
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn manifests() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("good.json"),
            r#"{"name":"强调","template":"**{{selection}}**","transform":"upper"}"#,
        )
        .unwrap();
        std::fs::write(
            tmp.path().join("bad.json"),
            r#"{"name":"bad","template":"x","script":"x"}"#,
        )
        .unwrap();
        let (p, n) = super::load(tmp.path()).unwrap();
        assert_eq!(n, 1);
        assert_eq!(p[0].apply("墨abc"), "**墨ABC**");
    }
}
