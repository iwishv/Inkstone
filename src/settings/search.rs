use super::window::Category::{self, *};
use super::*;
use extras::Tool;
pub(super) fn destinations() -> impl Iterator<Item = (Category, Option<Tool>)> {
    [Appearance, Fonts, Buttons, Writing, Keys, Publishing, Ai]
        .into_iter()
        .map(|c| (c, None))
        .chain(extras::TOOLS.into_iter().map(|t| (Appearance, Some(t))))
        .chain([(Maintenance, None)])
}
fn keywords(cat: Category, tool: Option<Tool>) -> &'static str {
    if let Some(t) = tool {
        return match t {
            Tool::Theme => "配色 文字颜色 背景色 强调色",
            Tool::Monitor => "内存 耗时 帧率 启动",
            Tool::Dav => "上传 下载 服务器",
            Tool::Plugins => "扩展 启用 禁用",
            Tool::Git => "提交 版本 状态",
        };
    }
    match cat {
        Appearance => {
            "语言 language 浅色 深色 跟随系统 纯白 暖纸 护眼绿 壁纸 背景图片 不透明度 自定义背景"
        }
        Fonts => "中文字体 英文字体 代码字体 正文字号 行距 段间距 正文宽度 font",
        Writing => "沉浸模式 段落聚焦 打字机模式 选中文字显示工具栏 光标",
        Buttons => "Markdown 格式工具栏 加粗 标题栏 查找 源码 预览 打开 保存 AI 助手 排序 隐藏",
        Keys => "组合键 按键 keyboard",
        Publishing => "编辑器排版 学术论文 简约 GitHub PDF Word LaTeX 模板 页边距 页眉 页脚 页码",
        Ai => "账号 登录 API Key 密钥 OpenAI ChatGPT Claude Gemini DeepSeek Nexus",
        Maintenance => {
            "启动时检查更新 自动下载稳定版 更新 缓存 诊断日志 诊断中心 新手引导 工作区快照 保存快照 恢复快照 恢复默认值"
        }
    }
}
pub(super) fn hit(cat: Category, tool: Option<Tool>, q: &str) -> Option<&'static str> {
    let label = tool.map(Tool::name).unwrap_or(cat.label());
    if !q.is_empty() && keywords(cat, tool).to_lowercase().contains(q) && q.contains(' ') {
        return Some(label);
    }
    let matches = |s: &&'static str| {
        s.to_lowercase().contains(q) || crate::locale::tr(s).to_lowercase().contains(q)
    };
    std::iter::once(label)
        .chain(keywords(cat, tool).split_whitespace())
        .find(matches)
        .or_else(|| {
            if cat == Keys {
                shortcuts::KEYS.iter().map(|b| b.label).find(matches)
            } else {
                None
            }
        })
}
impl Settings {
    pub(super) fn filter(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_lowercase()
    }
    pub(super) fn highlight(&self, label: &str, cx: &App) -> Div {
        let q = self.filter(cx);
        panel::row().when(!q.is_empty() && label.to_lowercase().contains(&q), |d| {
            d.rounded_md().bg(ink::active())
        })
    }
}
#[cfg(test)]
mod tests {
    use super::{Fonts, Publishing, destinations, hit};
    #[test]
    fn find_settings_by_option() {
        let find = |q| {
            destinations()
                .filter_map(|(c, t)| hit(c, t, q).map(|name| (c == Fonts, c == Publishing, name)))
                .collect::<Vec<_>>()
        };
        assert_eq!(find("行距"), [(true, false, "行距")]);
        assert_eq!(find("pdf"), [(false, true, "PDF")]);
        assert!(find("not-in-settings").is_empty());
    }
}
