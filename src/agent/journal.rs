use super::*;

pub(super) enum Action {
    Files(batch::Batch),
    Inline {
        id: tabs::split::Buffer,
        path: Option<PathBuf>,
        before: String,
        after: String,
    },
}
impl Action {
    pub fn label(&self) -> String {
        match self {
            Self::Files(b) => format!(
                "写入 · {}",
                b.files
                    .iter()
                    .map(|f| f.name.as_str())
                    .collect::<Vec<_>>()
                    .join("、")
            ),
            Self::Inline { path, .. } => format!(
                "改写 · {}",
                path.as_deref()
                    .map(workspace::label)
                    .unwrap_or("未命名".into())
            ),
        }
    }
    fn bytes(&self) -> usize {
        match self {
            Self::Files(b) => b
                .files
                .iter()
                .map(|f| f.new.len() + f.old.as_ref().map_or(0, String::len))
                .sum(),
            Self::Inline { before, after, .. } => before.len() + after.len(),
        }
    }
}
#[derive(Default)]
pub(super) struct Journal {
    pub open: bool,
    pub actions: Vec<Action>,
}
impl Journal {
    pub fn record(&mut self, action: Action) {
        self.actions.push(action);
        while self.actions.len() > 20
            || (self.actions.len() > 1
                && self.actions.iter().map(Action::bytes).sum::<usize>() > 16 * 1024 * 1024)
        {
            self.actions.remove(0);
        }
    }
}

impl Editor {
    pub(super) fn rollback_ai(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending
            || self.ai().running.is_some()
            || self.ai().plan.is_some()
            || self.ai().change.is_some()
        {
            return;
        }
        let journal = &mut self.ai().journal;
        if index >= journal.actions.len() {
            return;
        }
        let action = journal.actions.remove(index);
        let result = match &action {
            Action::Files(batch) => self.commit_files(batch, true, w, cx),
            Action::Inline {
                id,
                path,
                before,
                after,
            } => {
                if !self.buffer_id.same(id) || self.path != *path {
                    Err("请切回原标签后回滚".to_string())
                } else if self.live.as_ref().is_some_and(|l| l.marked.is_some())
                    || self.snapshot(cx) != *after
                    || path.as_ref().is_some_and(|p| {
                        work::read_bounded(p, self.saved.len()).as_ref().ok() != Some(&self.saved)
                    })
                {
                    Err("内容已变更，未覆盖手动修改".to_string())
                } else {
                    self.splice_doc(0..after.len(), before, w, cx);
                    Ok(())
                }
            }
        };
        let a = self.ai();
        a.status = match result {
            Ok(()) => "已回滚该次修改".into(),
            Err(msg) => {
                a.journal.actions.insert(index, action);
                msg
            }
        };
        cx.notify();
    }
}
