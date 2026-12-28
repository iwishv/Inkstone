use unicode_segmentation::UnicodeSegmentation;

// Byte positions refer to the input snapshot, never the painted grey text.
pub(super) struct Preview {
    pub block: usize,
    pub original: String,
    pub at: usize,
    pub shown: String,
    pub consumed: usize,
}

impl Preview {
    pub fn remaining(&self) -> &str {
        &self.shown[self.consumed..]
    }

    pub fn matches(&self, block: usize, text: &str, pos: usize) -> bool {
        block == self.block
            && pos == self.at + self.consumed
            && text[..pos].starts_with(&self.original[..self.at])
            && text.get(self.at..pos) == self.shown.get(..self.consumed)
            && text[pos..] == self.original[self.at..]
    }

    pub fn advance(&mut self, block: usize, text: &str, pos: usize) -> bool {
        let Some(n) = pos.checked_sub(self.at) else {
            return false;
        };
        if n <= self.consumed || n > self.shown.len() {
            return false;
        }
        let old = self.consumed;
        self.consumed = n;
        if self.matches(block, text, pos) {
            true
        } else {
            self.consumed = old;
            false
        }
    }

    pub fn extend(&mut self, output: &str) -> bool {
        let first = output.split(['\r', '\n']).next().unwrap_or("");
        let mut end = first.char_indices().nth(30).map_or(first.len(), |(i, _)| i);
        let limit = end != output.len() || first.chars().take(30).count() == 30;
        let suffix = &self.original[self.at..];
        if !suffix.is_empty() {
            // Withhold a possible echo of the right-hand text, even across chunks.
            let candidate = &first[..end];
            if let Some((i, _)) = candidate
                .char_indices()
                .find(|(i, _)| suffix.starts_with(&candidate[*i..]))
            {
                end = i;
            }
        }
        let next = first[..end].trim_end();
        if next.starts_with(&self.shown) {
            self.shown = next.to_owned();
        }
        limit
    }
}

pub(super) fn candidates(output: &str, suffix: &str) -> Vec<String> {
    let mut choices = Vec::new();
    for line in output.lines().take(8) {
        let text = line.trim_end();
        if text.is_empty() || text.starts_with("```") {
            continue;
        }
        let text = &text[..text.char_indices().nth(120).map_or(text.len(), |(i, _)| i)];
        let end = text
            .char_indices()
            .find(|(i, _)| suffix.starts_with(&text[*i..]))
            .map_or(text.len(), |(i, _)| i);
        let next = text[..end].trim_end_matches('↵').trim_end();
        if !next.is_empty() && !choices.iter().any(|v| v == next) {
            choices.push(next.to_string());
        }
        if choices.len() == 3 {
            break;
        }
    }
    choices
}
pub(crate) fn piece(s: &str) -> &str {
    let word = s.trim_start().split_word_bounds().next().unwrap_or("");
    &s[..s.len() - s.trim_start().len() + word.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn alternatives_keep_paragraph_breaks_out_of_ghost_text() {
        let choices = candidates("第一句↵新段\n另一句\n另一句\n最后一句", "");
        assert_eq!(choices, ["第一句↵新段", "另一句", "最后一句"]);
        assert_eq!(candidates("动态场景\n背景场景", "场景"), ["动态", "背景"]);
    }
    #[test]
    fn stable_overlap_and_reuse() {
        let mut p = Preview {
            block: 1,
            original: "用于场景".into(),
            at: 6,
            shown: String::new(),
            consumed: 0,
        };
        p.extend("动态场");
        assert_eq!(p.remaining(), "动态");
        p.extend("动态场景");
        assert!(p.advance(1, "用于动场景", 9));
        p.extend("其他结果");
        assert_eq!(p.remaining(), "态");
        assert!(!p.advance(1, "用于动态新场景", 12));
        assert!(!p.advance(2, "用于动态场景", 12));
        assert_eq!(piece("动态"), "动");
        assert_eq!(piece(" hello world"), " hello");
    }
}
