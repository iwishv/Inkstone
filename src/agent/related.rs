use super::folder;
use std::collections::HashMap;

// Sparse concept vector plus one hop through rare co-occurring terms.
const GROUPS: &[&[&str]] = &[
    &["显存", "gpu memory", "vram", "显卡内存"],
    &["内存", "memory usage", "ram usage"],
    &[
        "速度",
        "性能",
        "加速",
        "提速",
        "performance",
        "latency",
        "speed",
    ],
    &["神经网络", "neural network", "神经网路"],
    &["深度学习", "deep learning"],
    &["机器学习", "machine learning"],
    &["大模型", "语言模型", "llm", "language model"],
    &["人工智能", "artificial intelligence"],
    &["嵌入", "向量化", "embedding"],
    &["检索", "搜索", "查找", "retrieval", "search"],
    &["辐射场", "radiance field", "nerf"],
    &["三维", "3d", "three-dimensional"],
    &["重建", "reconstruction"],
    &["渲染", "rendering"],
    &[
        "损失函数",
        "目标函数",
        "loss function",
        "objective function",
    ],
    &["实验", "experiment", "试验"],
    &["论文", "文献", "paper", "publication"],
    &["摘要", "概要", "总结", "abstract", "summary"],
    &["会议", "例会", "meeting"],
    &["计划", "安排", "日程", "schedule"],
    &["待办", "任务", "todo", "task"],
    &["故障", "错误", "报错", "异常", "error", "failure"],
    &["备份", "backup", "备份副本"],
    &["恢复", "还原", "回滚", "rollback", "restore"],
    &["图片", "图像", "image", "picture"],
    &["汽车", "轿车", "automobile", "car"],
    &["费用", "成本", "开销", "cost"],
];
fn mentions(text: &str, term: &str) -> bool {
    if !term.is_ascii() {
        return text.contains(term);
    }
    text.match_indices(term).any(|(i, _)| {
        !text[..i].ends_with(|c: char| c.is_ascii_alphanumeric())
            && !text[i + term.len()..].starts_with(|c: char| c.is_ascii_alphanumeric())
    })
}
pub(crate) struct Related {
    concepts: Vec<&'static [&'static str]>,
    anchors: Vec<String>,
}
impl Related {
    pub fn build<'a>(query: &str, parts: impl Iterator<Item = &'a str>) -> Self {
        let query = query.to_lowercase();
        let concepts: Vec<_> = GROUPS
            .iter()
            .copied()
            .filter(|g| g.iter().any(|v| mentions(&query, v)))
            .collect();
        let mut freq = HashMap::<String, (usize, usize)>::new();
        let mut count = 0;
        let seeds = folder::terms(&query);
        for part in parts {
            count += 1;
            let hit = seeds.iter().any(|s| mentions(part, s));
            for term in folder::terms(part).into_iter().take(48) {
                if term.len() > 48
                    || seeds.contains(&term)
                    || matches!(
                        term.as_str(),
                        "the"
                            | "and"
                            | "with"
                            | "from"
                            | "for"
                            | "this"
                            | "一个"
                            | "可以"
                            | "我们"
                            | "进行"
                            | "以及"
                            | "使用"
                            | "通过"
                            | "这个"
                            | "如何"
                            | "什么"
                    )
                {
                    continue;
                }
                if freq.len() >= 50000 && !freq.contains_key(&term) {
                    continue;
                }
                let f = freq.entry(term).or_default();
                f.0 += 1;
                f.1 += usize::from(hit);
            }
        }
        let mut ranked: Vec<_> = freq
            .into_iter()
            .filter(|(_, (n, k))| *k > 0 && n > k && *n <= 2.max(count / 5))
            .collect();
        ranked.sort_by_key(|(s, (n, k))| {
            (
                std::cmp::Reverse(100 * k / n),
                std::cmp::Reverse(s.len()),
                s.clone(),
            )
        });
        let anchors = ranked.into_iter().take(12).map(|(s, _)| s).collect();
        Self { concepts, anchors }
    }
    pub fn score(&self, text: &str) -> usize {
        let direct = self
            .concepts
            .iter()
            .filter(|g| g.iter().any(|v| mentions(text, v)))
            .count();
        let shared = self.anchors.iter().filter(|s| mentions(text, s)).count();
        direct * 12 + shared.min(4)
    }
}
