use serde_json::Value;

fn estimate(text: &str) -> usize {
    let ascii = text.bytes().filter(u8::is_ascii).count();
    ascii.div_ceil(4) + text.chars().count() - ascii
}
#[derive(Default)]
pub(super) struct Usage {
    pub context: usize,
    pub input: usize,
    pub output: usize,
    pub estimated: bool,
    pub image: bool,
    pub window: Option<usize>,
}
impl Usage {
    pub fn start(&mut self, payload: &Value, images: bool) {
        self.image = images;
        self.context = estimate(payload["system"].as_str().unwrap_or_default())
            + payload["messages"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|m| 4 + estimate(m["content"].as_str().unwrap_or_default()))
                .sum::<usize>();
    }
    pub fn finish_round(&mut self, actual: Option<(usize, usize)>, reply: &str) {
        let (input, output) = actual.unwrap_or_else(|| {
            self.estimated = true;
            (self.context, estimate(reply))
        });
        self.context = input;
        self.input = self.input.saturating_add(input);
        self.output = self.output.saturating_add(output);
    }
    pub fn label(&self, busy: bool) -> String {
        let approx = if self.estimated || busy { "≈" } else { "" };
        let cap = self.window.map(|n| format!("/{n}")).unwrap_or_default();
        let note = if self.image && (self.estimated || busy) {
            " · 估算不含图片"
        } else {
            ""
        };
        if busy {
            format!("本轮上下文 ≈{}{cap} Token{note}", self.context)
        } else {
            format!(
                "上下文 {approx}{}{cap} · 本次 Token {approx}{} 入 / {} 出{note}",
                self.context, self.input, self.output
            )
        }
    }
}
