use super::*;

pub(super) struct Closed {
    pub(super) path: PathBuf,
    cursor: Option<usize>,
    scroll: f32,
    index: usize,
}

impl Tabs {
    fn pin(&mut self, i: usize) {
        if i < self.pinned {
            self.pinned -= 1;
            self.reorder(i, self.pinned);
        } else {
            self.reorder(i, self.pinned);
            self.pinned += 1;
        }
        self.welcome = false;
    }
    pub(super) fn remember_closed(
        &mut self,
        path: PathBuf,
        cursor: Option<usize>,
        scroll: f32,
        index: usize,
    ) {
        self.closed.retain(|c| c.path != path);
        self.closed.push_front(Closed {
            path,
            cursor,
            scroll,
            index,
        });
        self.closed.truncate(20);
    }
    pub(super) fn close_parked(&mut self, i: usize) -> bool {
        if i == self.index || i < self.pinned || i > self.parked.len() {
            return false;
        }
        let n = i - usize::from(i > self.index);
        let t = &self.parked[n];
        if t.dirty || t.autosave.recovered || t.text != t.saved {
            return false;
        }
        let t = self.parked.remove(n);
        if let Some(path) = t.path {
            self.remember_closed(path, t.cursor, t.scroll, i);
        }
        if i < self.index {
            self.index -= 1;
        }
        true
    }
}

impl Editor {
    pub(crate) fn pin_tab(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.pending || i > self.tabs.parked.len() {
            return;
        }
        self.tabs.pin(i);
        self.tabs.strip.scroll_to_item(self.tabs.index);
        self.persist(cx);
        cx.notify();
    }
    pub(crate) fn close_others(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending || i > self.tabs.parked.len() {
            return;
        }
        self.switch(i, w, cx);
        if self.tabs.index != i {
            return;
        }
        let mut kept = 0;
        for n in (self.tabs.pinned..=self.tabs.parked.len()).rev() {
            if n != self.tabs.index && !self.tabs.close_parked(n) {
                kept += 1;
            }
        }
        if kept > 0 {
            self.message = format!("已保留 {kept} 个有未保存内容的标签");
        }
        self.tabs.strip.scroll_to_item(self.tabs.index);
        self.persist(cx);
        cx.notify();
    }
    pub(crate) fn reopen_tab(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        let mut skipped = 0;
        while let Some(c) = self.tabs.closed.pop_front() {
            if self.path.as_ref().is_some_and(|p| same(p, &c.path)) || self.tabs.contains(&c.path) {
                continue;
            }
            let Ok(mut t) = Tab::read(c.path.clone()) else {
                skipped += 1;
                continue;
            };
            t.cursor = c.cursor;
            t.scroll = c.scroll;
            if !self.append(t, w, cx) {
                self.tabs.closed.push_front(c);
                return;
            }
            let i = c.index.clamp(self.tabs.pinned, self.tabs.parked.len());
            self.tabs.reorder(self.tabs.index, i);
            self.tabs.remember(&c.path);
            self.tabs.strip.scroll_to_item(i);
            self.persist(cx);
            cx.notify();
            return;
        }
        self.message = if skipped > 0 {
            "最近关闭的文件已移动或无法读取"
        } else {
            "没有可恢复的标签"
        }
        .into();
        cx.notify();
    }
}
#[cfg(test)]
mod tests {
    use super::{Tab, Tabs};
    #[test]
    fn protect_and_reorder() {
        let mut t = Tabs::default();
        for path in ["a", "b", "c"] {
            t.parked.push(Tab {
                path: Some(path.into()),
                ..Default::default()
            });
        }
        t.pin(3);
        assert_eq!(t.index, 1);
        assert_eq!(t.parked[0].path.as_deref(), Some(std::path::Path::new("c")));
        assert!(!t.close_parked(0));
        t.parked[1].dirty = true;
        assert!(!t.close_parked(2));
        t.parked[1].dirty = false;
        t.parked[1].autosave.recovered = true;
        assert!(!t.close_parked(2));
        assert!(t.close_parked(3));
        assert_eq!(t.closed.front().unwrap().path, std::path::Path::new("b"));
    }
    #[test]
    fn history_is_bounded_and_unique() {
        let mut t = Tabs::default();
        for i in 0..30 {
            t.remember_closed(format!("{i}.md").into(), None, 0., i);
        }
        t.remember_closed("20.md".into(), Some(7), -5., 0);
        assert_eq!(t.closed.len(), 20);
        assert_eq!(t.closed[0].cursor, Some(7));
        assert_eq!(t.closed[1].index, 29);
    }
}
