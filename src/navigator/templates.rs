use super::*;
pub(super) fn items(root: Option<&Path>) -> Vec<Choice> {
    let mut items:Vec<_>=[
        ("论文阅读","# 论文阅读\n\n- 作者：\n- 来源：\n\n## 研究问题\n\n## 方法与贡献\n\n## 实验与局限\n\n## 我的思考\n"),
        ("实验记录","# 实验记录\n\n## 假设\n\n## 环境与参数\n\n## 结果\n\n| 指标 | 基线 | 本次 |\n| --- | --- | --- |\n|  |  |  |\n\n## 结论\n"),
        ("会议纪要","# 会议纪要\n\n参会人：\n\n## 议题\n\n## 决定\n\n## 后续行动\n\n- [ ] 负责人 / 截止时间\n"),
        ("每日计划","# 每日计划\n\n## 今日重点\n\n- [ ] \n\n## 随记\n\n## 复盘\n")
    ].into_iter().map(|(title,body)|Choice{caption:title.into(),detail:"内置".into(),path:None,insert:Some(body.into())}).collect();
    if let Some(root) = root {
        let dir = root.join("模板");
        if dir.symlink_metadata().is_ok_and(|m| m.is_dir())
            && let Ok(entries) = fs::read_dir(&dir)
        {
            for e in entries.flatten().take(1000) {
                let Ok(name) = e.file_name().into_string() else {
                    continue;
                };
                if !name.starts_with('.')
                    && name.to_lowercase().ends_with(".md")
                    && e.file_type().is_ok_and(|t| t.is_file())
                {
                    items.push(Choice {
                        caption: name,
                        detail: "工作区".into(),
                        path: Some(e.path()),
                        insert: None,
                    });
                }
            }
            items[4..].sort_by(|a, b| a.caption.cmp(&b.caption));
        }
    }
    items
}
pub(super) fn content(item: &Choice, root: Option<&Path>) -> Result<String, String> {
    if let Some(body) = &item.insert {
        return Ok(body.clone());
    }
    let p = agent::work::resolve(root.ok_or("请打开目录")?, &format!("模板/{}", item.caption))?;
    let body = agent::work::read(&p)?;
    if body.trim().is_empty() || body.contains('\0') {
        return Err("模板为空或不是有效文本".into());
    }
    Ok(body)
}
