use super::*;
use std::process::Command;
#[derive(Clone, Copy)]
pub(super) enum Op {
    Status,
    Diff,
    History,
    Stage,
    Unstage,
    Commit,
}
use Op::*;
fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "--no-pager",
            "--literal-pathspecs",
            "-c",
            "color.ui=false",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.quotePath=false",
        ])
        .args(args)
        .output()
        .map_err(|_| "无法运行 Git，请检查安装和 PATH")?;
    let ok = output.status.success();
    let bytes = if ok { output.stdout } else { output.stderr };
    let mut text = String::from_utf8_lossy(&bytes[..bytes.len().min(32768)])
        .trim()
        .to_owned();
    if bytes.len() > 32768 {
        text.push_str("\n…内容已截断");
    }
    if ok { Ok(text) } else { Err(text) }
}
fn run(root: &Path, target: Option<&Path>, op: Op, msg: &str) -> Result<String, String> {
    if git(root, &["rev-parse", "--is-inside-work-tree"])? != "true" {
        return Err("请打开 Git 工作目录".into());
    }
    if matches!(op, Status) {
        return git(root, &["status", "--short", "--branch", "--", "."]);
    }
    if matches!(op, History) {
        return git(root, &["log", "-20", "--oneline", "--", "."]);
    }
    let file = target
        .and_then(|p| p.strip_prefix(root).ok())
        .and_then(Path::to_str)
        .ok_or("请打开工作目录中的笔记")?;
    let path = crate::agent::work::resolve(root, file)?;
    if !path.is_file() {
        return Err("本地文件不存在".into());
    }
    match op {
        Diff => {
            let a = git(
                root,
                &["diff", "--no-ext-diff", "--no-textconv", "--", file],
            )?;
            let b = git(
                root,
                &[
                    "diff",
                    "--cached",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--",
                    file,
                ],
            )?;
            Ok(format!("未暂存\n{a}\n\n已暂存\n{b}"))
        }
        Stage => git(root, &["add", "--", file]),
        Unstage => {
            if git(root, &["rev-parse", "--verify", "HEAD"]).is_ok() {
                git(root, &["restore", "--staged", "--", file])
            } else {
                git(root, &["rm", "--cached", "--", file])
            }
        }
        Commit => {
            if msg.trim().is_empty() {
                return Err("请填写提交说明".into());
            }
            if !git(
                root,
                &[
                    "diff",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--name-only",
                    "--",
                    file,
                ],
            )?
            .is_empty()
                || git(
                    root,
                    &[
                        "diff",
                        "--cached",
                        "--no-ext-diff",
                        "--no-textconv",
                        "--name-only",
                        "--",
                        file,
                    ],
                )?
                .is_empty()
            {
                return Err("请先暂存当前笔记的全部修改".into());
            }
            git(root, &["commit", "--only", "-m", msg, "--", file])
        }
        _ => unreachable!(),
    }
}
impl Editor {
    pub(super) fn git_run(&mut self, op: Op, cx: &mut Context<Self>) {
        let e = &mut self.settings.extras;
        if e.busy {
            return;
        }
        let Some(root) = e.root.clone() else {
            e.notice = "请先打开目录".into();
            cx.notify();
            return;
        };
        if self.tree.as_ref().map(|t| &t.root) != Some(&root) || self.path != e.target {
            e.notice = "文件已切换，请重新打开面板".into();
            cx.notify();
            return;
        }
        if self.dirty && matches!(op, Stage | Commit) {
            e.notice = "请先保存当前笔记".into();
            cx.notify();
            return;
        }
        let target = e.target.clone();
        let msg = e.value(0, cx);
        let id = e.generation;
        e.busy = true;
        e.notice = "Git 正在处理…".into();
        cx.notify();
        let job = cx
            .background_executor()
            .spawn(async move { run(&root, target.as_deref(), op, &msg) });
        cx.spawn(async move |weak, cx| {
            let result = job.await;
            let _ = weak.update(cx, |s, cx| {
                let e = &mut s.settings.extras;
                if e.generation != id {
                    return;
                }
                e.busy = false;
                match result {
                    Ok(text) => {
                        e.report = text;
                        e.notice = match op {
                            Stage => "已暂存",
                            Unstage => "已取消暂存",
                            Commit => "本地提交成功",
                            _ => "已读取磁盘版本",
                        }
                        .into();
                    }
                    Err(err) => {
                        e.report = err;
                        e.notice = "操作未完成".into();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn git_panel(&self, cx: &mut Context<Self>) -> Div {
        let e = &self.settings.extras;
        let action = |title: &'static str, op, cx: &mut Context<Self>| {
            button(title)
                .text_xs()
                .on_click(cx.listener(move |s, _, _, cx| s.git_run(op, cx)))
        };
        extras::stack()
            .child(
                panel::row()
                    .child(action("目录状态", Status, cx))
                    .child(action("提交历史", History, cx)),
            )
            .child(panel::section("当前笔记 · 只操作保存到磁盘的版本"))
            .child(
                e.target
                    .as_ref()
                    .map(|p| workspace::label(p))
                    .unwrap_or_else(|| "未打开".into()),
            )
            .child(
                panel::row()
                    .child(action("差异", Diff, cx))
                    .child(action("暂存", Stage, cx))
                    .child(action("取消暂存", Unstage, cx)),
            )
            .child(e.field(0))
            .child(action("仅提交当前笔记到本地", Commit, cx))
            .child(
                div()
                    .p_2()
                    .rounded_md()
                    .bg(ink::sidebar())
                    .text_xs()
                    .child(e.report.clone()),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::{Op, git, run};
    #[test]
    fn commits_only_the_note() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        git(&root, &["init", "-q"]).unwrap();
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
            ("commit.gpgSign", "false"),
            ("core.hooksPath", "disabled-hooks"),
        ] {
            git(&root, &["config", "--local", key, value]).unwrap();
        }
        for name in ["a.md", "b.md"] {
            std::fs::write(root.join(name), "text").unwrap();
            run(&root, Some(&root.join(name)), Op::Stage, "").unwrap();
        }
        let path = root.join("a.md");
        run(&root, Some(&path), Op::Commit, "test").unwrap();
        assert_eq!(
            git(&root, &["ls-tree", "--name-only", "HEAD"]).unwrap(),
            "a.md"
        );
        assert_eq!(
            git(&root, &["diff", "--cached", "--name-only"]).unwrap(),
            "b.md"
        );
        run(&root, Some(&root.join("b.md")), Op::Unstage, "").unwrap();
        assert!(
            git(&root, &["diff", "--cached", "--name-only"])
                .unwrap()
                .is_empty()
        );
    }
}
