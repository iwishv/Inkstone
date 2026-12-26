use super::*;
#[cfg(all(target_os = "macos", not(feature = "portable-pdf")))]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
#[cfg(all(target_os = "macos", not(feature = "portable-pdf")))]
use std::ffi::{CStr, CString, c_void};
use std::{cell::Cell, path::Path, rc::Rc};
#[cfg(all(target_os = "macos", not(feature = "portable-pdf")))]
unsafe extern "C" {
    fn ink_pdf_open(path: *const i8, page: usize) -> *mut c_void;
    fn ink_pdf_close(p: *mut c_void);
    fn ink_pdf_frame(p: *mut c_void, host: *mut c_void, x: f64, y: f64, width: f64, height: f64);
    fn ink_pdf_selection(p: *mut c_void, page: *mut usize) -> *mut i8;
    fn ink_pdf_action(p: *mut c_void, action: i32, text: *const i8) -> i32;
}
pub(crate) struct Reader {
    #[cfg(all(target_os = "macos", not(feature = "portable-pdf")))]
    view: *mut c_void,
    #[cfg(not(all(target_os = "macos", not(feature = "portable-pdf"))))]
    pub(super) view: super::portable::View,
    path: PathBuf,
    note: Entity<InputState>,
    dirty: Cell<bool>,
}
#[cfg(all(target_os = "macos", not(feature = "portable-pdf")))]
impl Drop for Reader {
    fn drop(&mut self) {
        unsafe { ink_pdf_close(self.view) }
    }
}
pub(crate) fn is_pdf(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}
#[cfg(not(all(target_os = "macos", not(feature = "portable-pdf"))))]
impl Reader {
    fn action(&self, n: i32, text: &str) -> bool {
        self.view.action(n, text)
    }
    fn selection(&self) -> (usize, String) {
        self.view.selection()
    }
    fn hide(&self) {}
}
#[cfg(all(target_os = "macos", not(feature = "portable-pdf")))]
impl Reader {
    #[cfg(feature = "layout-test")]
    pub(crate) fn check_annotations(&self, path: &Path) {
        assert!(self.action(99, ""));
        assert!(!self.selection().1.is_empty());
        assert!(self.action(4, ""));
        assert!(self.action(5, ""));
        assert!(self.action(6, "测试批注"));
        assert!(self.action(7, path.to_str().unwrap()));
        assert!(!self.action(7, path.to_str().unwrap()));
    }
    fn action(&self, n: i32, t: &str) -> bool {
        CString::new(t).is_ok_and(|s| unsafe { ink_pdf_action(self.view, n, s.as_ptr()) != 0 })
    }
    pub fn hide(&self) {
        unsafe { ink_pdf_frame(self.view, std::ptr::null_mut(), 0., 0., 0., 0.) }
    }
    fn selection(&self) -> (usize, String) {
        let mut page = 1;
        unsafe {
            let p = ink_pdf_selection(self.view, &mut page);
            if p.is_null() {
                return (page, String::new());
            }
            let text = CStr::from_ptr(p).to_string_lossy().trim().to_owned();
            libc::free(p.cast());
            (page, text)
        }
    }
}
impl Editor {
    pub(crate) fn pdf_dirty(&self) -> bool {
        self.reader.as_ref().is_some_and(|p| p.dirty.get())
    }
    pub(crate) fn open_pdf(
        &mut self,
        path: PathBuf,
        page: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.reader.as_ref().is_some_and(|v| v.dirty.get()) {
            self.message = "请先另存 PDF 批注副本".into();
            cx.notify();
            return;
        }
        #[cfg(not(all(target_os = "macos", not(feature = "portable-pdf"))))]
        let view = match super::portable::View::open(&path, page) {
            Ok(view) => view,
            Err(e) => {
                self.message = e;
                cx.notify();
                return;
            }
        };
        #[cfg(all(target_os = "macos", not(feature = "portable-pdf")))]
        let view = {
            let Ok(file) = CString::new(path.as_os_str().as_encoded_bytes()) else {
                return;
            };
            let view = unsafe { ink_pdf_open(file.as_ptr(), page) };
            if view.is_null() {
                self.message = "PDF 已加密或无法打开".into();
                cx.notify();
                return;
            }
            view
        };
        self.reader = Some(Rc::new(Reader {
            view,
            path,
            note: cx.new(|cx| InputState::new(w, cx).placeholder("选中文字后输入批注…")),
            dirty: Cell::new(false),
        }));
        self.visible = false;
        self.split = None;
        self.message = "PDF · 选中文字可高亮、批注或引用".into();
        cx.notify();
    }
    pub(crate) fn follow_pdf(
        &mut self,
        text: &str,
        at: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        static LINK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new(r"\[[^\]\n]*\]\(file://(/[^)\n]+)#page=([0-9]+)\)").unwrap()
        });
        let Some(m) = LINK
            .captures_iter(text)
            .find(|m| m.get(0).unwrap().range().contains(&at))
        else {
            return false;
        };
        let Some(path) = reqwest::Url::parse(&format!("file://{}", &m[1]))
            .ok()
            .filter(|u| u.host_str().is_none())
            .and_then(|u| u.to_file_path().ok())
        else {
            return false;
        };
        if !is_pdf(&path) || !path.is_file() {
            self.message = "找不到引用的 PDF".into();
            cx.notify();
            return true;
        }
        self.open_pdf(path, m[2].parse().unwrap_or(1), w, cx);
        true
    }
    fn pdf_action(&mut self, n: i32, w: &mut Window, cx: &mut Context<Self>) {
        let Some(pdf) = self.reader.clone() else {
            return;
        };
        #[cfg(not(all(target_os = "macos", not(feature = "portable-pdf"))))]
        if n == 12 {
            pdf.view.toggle_clip();
            cx.notify();
            return;
        } else if matches!(n, 13 | 14) {
            let result = (|| -> Result<(), String> {
                if self.pending || self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
                    return Err("请先结束当前编辑".into());
                }
                let (page, bytes) = pdf.view.excerpt()?;
                let path =
                    reqwest::Url::from_file_path(&pdf.path).map_err(|_| "无法创建 PDF 链接")?;
                let link = format!(
                    "[{} · 第 {} 页]({}#page={})",
                    workspace::label(&pdf.path).replace(['[', ']', '\n', '\r'], ""),
                    page,
                    path.as_str().replace(')', "%29").replace('(', "%28"),
                    page
                );
                if n == 14 {
                    self.recognize_math(bytes, Some(link), w, cx);
                    return Ok(());
                }
                let note = self.path.as_ref().ok_or("请先保存笔记，再插入框选图片")?;
                let images = media::attachments(note, &[bytes]).map_err(|e| e.to_string())?;
                let text = format!("\n\n{}\n\n{link}\n\n", images[0]).replace('\n', self.newline);
                self.insert_note(&text, w, cx);
                self.message = platform::hint("已插入摘录 · ⌘点击链接返回原页");
                Ok(())
            })();
            if let Err(e) = result {
                self.message = e;
            }
            cx.notify();
            return;
        }
        match n {
            0..=6 => {
                let note = pdf.note.read(cx).value().to_string();
                if n == 6 && note.trim().is_empty() {
                    self.message = "请填写批注".into();
                } else if !pdf.action(n, &note) {
                    self.message = "请先选择文字，并确认 PDF 允许批注".into();
                } else if n >= 4 {
                    pdf.dirty.set(true);
                    if n == 6 {
                        pdf.note.update(cx, |v, cx| v.set_value("", w, cx));
                    }
                    self.message = "已标注 · 请另存 PDF 副本".into();
                }
            }
            7 => {
                let picker = cx.prompt_for_new_path(
                    pdf.path.parent().unwrap_or(Path::new(".")),
                    Some("论文-批注.pdf"),
                );
                cx.spawn_in(w, async move |editor, cx| {
                    if let Ok(Ok(Some(path))) = picker.await {
                        let _ = editor.update_in(cx, |s, _, cx| {
                            if is_pdf(&path) && pdf.action(7, &path.to_string_lossy()) {
                                pdf.dirty.set(false);
                                s.message = "已另存 PDF 副本".into();
                            } else {
                                s.message = "保存失败，请使用未占用的 .pdf 文件名".into();
                            }
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
            8 | 9 => {
                if self.pending || self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
                    return;
                }
                let (page, text) = pdf.selection();
                if text.is_empty() {
                    self.message = "请在 PDF 中选择文字".into();
                } else if n == 9 {
                    self.explain_excerpt(text, w, cx);
                } else {
                    let Ok(path) = reqwest::Url::from_file_path(&pdf.path) else {
                        self.message = "无法创建本地 PDF 链接".into();
                        cx.notify();
                        return;
                    };
                    let title = workspace::label(&pdf.path).replace(['[', ']'], "");
                    let quote = format!(
                        "\n\n> {}\n\n[{} · 第 {} 页]({}#page={})\n\n",
                        text.lines().collect::<Vec<_>>().join("\n> "),
                        title,
                        page,
                        path,
                        page
                    )
                    .replace('\n', self.newline);
                    self.insert_note(&quote, w, cx);
                    self.message = platform::hint("已引用 · ⌘点击链接返回原页");
                }
            }
            _ => {
                if pdf.dirty.get() && n == 10 {
                    self.message = "请先另存批注，或选择放弃".into();
                } else if n == 11 {
                    let answer = w.prompt(
                        PromptLevel::Warning,
                        "放弃所有未另存的 PDF 批注？",
                        None,
                        &[PromptButton::cancel("取消"), PromptButton::new("放弃批注")],
                        cx,
                    );
                    cx.spawn_in(w, async move |editor, cx| {
                        if matches!(answer.await, Ok(1)) {
                            let _ = editor.update_in(cx, |s, w, cx| {
                                if s.reader
                                    .as_ref()
                                    .is_some_and(|current| Rc::ptr_eq(current, &pdf))
                                {
                                    pdf.hide();
                                    s.reader = None;
                                    w.focus(&s.focus);
                                    cx.notify();
                                }
                            });
                        }
                    })
                    .detach();
                } else {
                    pdf.hide();
                    self.reader = None;
                    w.focus(&self.focus);
                }
            }
        }
        cx.notify();
    }
    pub(crate) fn insert_note(&mut self, text: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending || self.live.as_ref().is_some_and(|l| l.marked.is_some()) {
            return;
        }
        let at = self
            .selection_range()
            .map(|r| r.end)
            .unwrap_or_else(|| self.snapshot(cx).len());
        self.splice_doc(at..at, text, w, cx);
    }
    pub(crate) fn pdf_panel(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let pdf = self.reader.as_ref().unwrap().clone();
        let btn = |n, label| {
            button(label)
                .text_xs()
                .px_1()
                .on_click(cx.listener(move |s, _, w, cx| s.pdf_action(n, w, cx)))
        };
        let mut bar = div().flex().flex_wrap().gap_1().items_center();
        for (n, name) in [
            "上一页",
            "下一页",
            "＋",
            "−",
            "高亮",
            "划线",
            "批注",
            "另存",
            "引用",
            "AI 解释",
            "关闭",
        ]
        .iter()
        .enumerate()
        {
            bar = bar.child(btn(n as i32, *name));
        }
        #[cfg(not(all(target_os = "macos", not(feature = "portable-pdf"))))]
        {
            bar = bar.child(btn(
                12,
                if pdf.view.clipping.get() {
                    "退出框选"
                } else {
                    "框选"
                },
            ));
            if pdf.view.clipping.get() {
                bar = bar.child(btn(13, "插入图片")).child(btn(14, "转 LaTeX"));
            }
        }
        if pdf.dirty.get() {
            bar = bar.child(btn(11, "放弃批注并关闭").text_color(ink::danger()));
        }
        let hidden = self.settings.open || self.library.open || self.nav.mode.is_some();
        if hidden {
            pdf.hide();
        }
        div()
            .w(w.viewport_size().width * 0.45)
            .min_w_0()
            .flex()
            .flex_col()
            .bg(ink::paper())
            .border_l_1()
            .border_color(ink::line())
            .child(bar)
            .child(Input::new(&pdf.note))
            .when(!hidden, |d| {
                #[cfg(not(all(target_os = "macos", not(feature = "portable-pdf"))))]
                {
                    d.child(pdf.view.panel(w, pdf.clone(), cx))
                }
                #[cfg(all(target_os = "macos", not(feature = "portable-pdf")))]
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |b, _, w, _| {
                            if let Ok(h) = HasWindowHandle::window_handle(w)
                                && let RawWindowHandle::AppKit(raw) = h.as_raw()
                            {
                                unsafe {
                                    ink_pdf_frame(
                                        pdf.view,
                                        raw.ns_view.as_ptr(),
                                        f32::from(b.left()) as _,
                                        f32::from(b.top()) as _,
                                        f32::from(b.size.width) as _,
                                        f32::from(b.size.height) as _,
                                    );
                                }
                            }
                        },
                    )
                    .w_full()
                    .flex_1(),
                )
            })
    }
}
