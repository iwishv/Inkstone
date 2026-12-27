use super::*;

impl Editor {
    pub(crate) fn save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        if !self.pending {
            self.save_then(None, window, cx);
        }
    }
    pub(crate) fn request_exit(&mut self, exit: Exit, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(exit, Exit::Tab) && self.pdf_dirty() {
            self.message = "PDF 有未保存的批注，请先另存或放弃批注".into();
            window.activate_window();
            cx.notify();
            return;
        }
        if self.pending {
            return;
        }
        if !self.autosave.recovered && self.snapshot(cx) == self.saved {
            self.autosave.clear();
            self.complete_exit(exit, window, cx);
            return;
        }
        self.pending = true;
        window.activate_window();
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!(
                "要保存对「{}」的更改吗？",
                self.path
                    .as_ref()
                    .map(|p| workspace::label(p))
                    .unwrap_or("未命名笔记".into())
            ),
            Some("选择“不保存”将丢失本次更改。"),
            &[
                PromptButton::ok("保存"),
                PromptButton::cancel("取消"),
                PromptButton::new("不保存"),
            ],
            cx,
        );
        cx.spawn_in(window, async move |editor, cx| {
            let choice = answer.await;
            let _ = editor.update_in(cx, |s, w, cx| {
                s.pending = false;
                match choice {
                    Ok(0) => s.save_then(Some(exit), w, cx),
                    Ok(2) => {
                        s.autosave.clear();
                        s.discard_tab();
                        s.complete_exit(exit, w, cx)
                    }
                    _ => {}
                }
            });
        })
        .detach();
    }
    pub(crate) fn save_then(
        &mut self,
        exit: Option<Exit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let conflict = self.path.as_ref().is_some_and(|p| {
            !std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && !m.permissions().readonly())
                || std::fs::read_to_string(p).ok().as_ref() != Some(&self.saved)
        });
        if conflict {
            self.message = "文件已在外部改变或无法写入，请另存副本".into();
            cx.notify();
        }
        if let Some(path) = self.path.clone().filter(|_| !conflict) {
            if self.write_note(path, cx) {
                if let Some(exit) = exit {
                    self.complete_exit(exit, window, cx);
                }
            }
            return;
        }
        let dir = self
            .tree
            .as_ref()
            .map(Tree::parent)
            .or_else(|| std::env::home_dir())
            .unwrap_or_default();
        self.pending = true;
        let picker = cx.prompt_for_new_path(
            &dir,
            Some(if conflict {
                "更改副本.md"
            } else {
                "未命名.md"
            }),
        );
        cx.spawn_in(window, async move |editor, cx| {
            let result = picker.await;
            let _ = editor.update_in(cx, |s, w, cx| {
                s.pending = false;
                let pending_import = s.media.pending.take();
                match result {
                    Ok(Ok(Some(path))) if !conflict || s.path.as_ref() != Some(&path) => {
                        if s.write_note(path, cx) {
                            if let Some(import) = pending_import {
                                s.import_images(import, w, cx);
                            }
                            if let Some(exit) = exit {
                                s.complete_exit(exit, w, cx);
                            }
                        }
                    }
                    Ok(Ok(Some(_))) => {
                        s.message = "原文件已改变，请使用其他文件名".into();
                        cx.notify();
                    }
                    Ok(Ok(None)) => (),
                    _ => {
                        s.message = "无法打开保存窗口".into();
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
    pub(crate) fn write_note(&mut self, path: PathBuf, cx: &mut Context<Self>) -> bool {
        if self.tabs.contains(&path) {
            self.message = "此文件已在其他标签打开，请另选位置".into();
            cx.notify();
            return false;
        }
        let text = self.snapshot(cx);
        let result = if self.path.as_ref() == Some(&path) {
            recovery::save_existing(&path, &self.saved, &text)
        } else {
            versions::save(&path, &text, None)
        };
        let success = result.is_ok();
        match result {
            Ok(()) => {
                self.autosave.clear();
                self.saved = text;
                self.dirty = false;
                self.tabs.remember(&path);
                self.path = Some(path);
                if let Some(tree) = &mut self.tree {
                    let _ = tree.refresh();
                }
                self.message = "已保存".into()
            }
            Err(e) => self.message = e.to_string(),
        }
        cx.notify();
        success
    }
    pub(crate) fn open(&mut self, _: &Open, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(false, window, cx)
    }
    pub(crate) fn pick(&mut self, folder: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Let GPUI release the current event borrow before AppKit changes focus.
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: !folder,
            prompt: Some(if folder { "打开目录" } else { "打开" }.into()),
        });
        cx.spawn_in(window, async move |editor, cx| {
            let result = picker.await;
            let _ = editor.update_in(cx, |s, w, cx| match result {
                Ok(Ok(Some(paths))) => {
                    for path in paths {
                        if folder {
                            s.open_folder(path, w, cx)
                        } else if reader::is_pdf(&path) {
                            s.open_pdf(path, 0, w, cx);
                        } else if path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("bib"))
                        {
                            s.import_bib(Some(path), None, cx);
                        } else if workspace::note(&path) {
                            s.load(path, w, cx)
                        } else {
                            s.message = "请选择 Markdown、TXT、PDF 或 BibTeX 文件".into();
                            cx.notify();
                        }
                    }
                }
                Ok(Ok(None)) => (),
                _ => {
                    s.message = "无法打开选择窗口".into();
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
