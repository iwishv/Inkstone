use super::*;
use std::path::Path;

const LIMIT: usize = 16 * 1024;
fn folder() -> Result<PathBuf, String> {
    let root = platform::data_path("skills").ok_or("找不到本地设置目录")?;
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    if !root.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err("Skill 目录不能是链接".into());
    }
    Ok(root)
}
fn list(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = std::fs::read_dir(root)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|e| e.eq_ignore_ascii_case("md"))
                && !p.file_name().unwrap().to_string_lossy().starts_with('.')
        })
        .collect::<Vec<_>>();
    files.sort();
    Ok(files)
}
fn fill(path: &Path, prompt: &str) -> Result<String, String> {
    let text =
        work::read_bounded(path, LIMIT).map_err(|_| "请选择 16 KiB 以内的 UTF-8 Markdown 文件")?;
    let text = text.trim();
    if text.is_empty() || super::references::REF.is_match(text) || text.starts_with("/工具") {
        return Err("Skill 不能为空或包含 @ 引用、工具指令".into());
    }
    Ok(if let Some((head, tail)) = text.split_once("{{input}}") {
        format!("{head}{prompt}{tail}")
    } else {
        format!("{text}\n\n{prompt}")
    })
}

impl Editor {
    pub(super) fn skill_list(&self, cx: &mut Context<Self>) -> Div {
        let a = self.agent.as_ref().unwrap();
        let mut view = div().flex().flex_col().gap_1().child(
            div()
                .flex()
                .flex_wrap()
                .child(button("自定义 Skill").on_click(cx.listener(|s, _, _, cx| {
                    match folder().and_then(|p| list(&p)) {
                        Ok(files) => {
                            s.ai().skills = Some(files);
                            s.ai().status.clear();
                        }
                        Err(e) => s.ai().status = e,
                    }
                    cx.notify();
                })))
                .child(button("打开目录").on_click(cx.listener(|s, _, _, cx| {
                    match folder() {
                        Ok(p) => cx.open_with_system(&p),
                        Err(e) => s.ai().status = e,
                    }
                    cx.notify();
                }))),
        );
        if let Some(files) = &a.skills {
            view=view.child(div().text_xs().child(crate::locale::tr("添加 .md 后点击自定义 Skill 刷新。{{input}} 代表当前输入。点击名称填入，确认后再发送。")));
            for (i, path) in files.iter().enumerate() {
                let label = path.file_stem().unwrap().to_string_lossy().to_string();
                let path = path.clone();
                view = view.child(
                    div()
                        .id(("skill", i))
                        .cursor_pointer()
                        .text_color(ink::accent())
                        .child(label)
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let a = s.ai();
                            let value = a.prompt.read(cx).value().to_string();
                            match fill(&path, &value) {
                                Ok(text) => {
                                    a.work.drawer = false;
                                    a.status = "已填入 Skill，请检查内容与发送范围".into();
                                    a.prompt.update(cx, |v, cx| {
                                        v.set_value(text, w, cx);
                                        v.focus(w, cx);
                                    });
                                }
                                Err(e) => a.status = e,
                            }
                            cx.notify();
                        })),
                );
            }
        }
        view
    }
}

#[cfg(test)]
mod tests {
    use super::{fill, list};
    #[test]
    fn local_markdown_requires_explicit_selection() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("说明.md");
        std::fs::write(&path, "解释：{{input}}").unwrap();
        std::fs::write(tmp.path().join(".ignore.md"), "隐藏").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&path, tmp.path().join("link.md")).unwrap();
        assert_eq!(list(tmp.path()).unwrap(), [path.clone()]);
        assert_eq!(fill(&path, "原文").unwrap(), "解释：原文");
        std::fs::write(&path, "联系 a@example.org").unwrap();
        assert!(fill(&path, "").is_ok());
        std::fs::write(&path, "@{secret.md}").unwrap();
        assert!(fill(&path, "").is_err());
    }
}
