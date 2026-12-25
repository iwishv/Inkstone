use super::*;

use serde::{Deserialize, Serialize};
pub(super) const CHATGPT: usize = 7;
pub(super) const SERVICES: [(&str, &str); 8] = [
    ("Nexus", "https://nexusapi.dpdns.org/v1"),
    ("OpenAI API", "https://api.openai.com/v1"),
    ("Claude", "https://api.anthropic.com/v1"),
    (
        "Gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai",
    ),
    ("DeepSeek", "https://api.deepseek.com/v1"),
    ("Ollama", "http://localhost:11434/v1"),
    ("自定义", ""),
    ("OpenAI", "ChatGPT · Codex"),
];
#[derive(Serialize, Deserialize, Clone, Default)]
pub(super) struct Profile {
    pub(super) base: String,
    pub(super) models: Vec<String>,
    pub(super) key: bool,
}
#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Config {
    pub(super) profiles: Vec<Profile>,
    pub(super) provider: usize,
    pub(super) model: usize,
    // Preserve previously saved custom prompts without using them in chat.
    #[serde(rename = "commands", skip_serializing_if = "Option::is_none")]
    legacy_commands: Option<[String; 4]>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            profiles: SERVICES
                .iter()
                .map(|(_, url)| Profile {
                    base: url.to_string(),
                    ..Default::default()
                })
                .collect(),
            provider: 0,
            model: 0,
            legacy_commands: None,
        }
    }
}
impl Config {
    pub(super) fn file() -> Option<PathBuf> {
        if cfg!(feature = "layout-test") {
            return None;
        }
        Some(
            PathBuf::from(std::env::var_os("HOME")?)
                .join("Library/Application Support/Inkstone/ai.json"),
        )
    }
    pub(super) fn read() -> Self {
        Self::file()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|data| serde_json::from_slice::<Self>(&data).ok())
            .map(|mut c| {
                if c.profiles.len() == CHATGPT {
                    c.profiles.push(Self::default().profiles[CHATGPT].clone());
                }
                c
            })
            .filter(|c| c.profiles.len() == SERVICES.len() && c.provider < SERVICES.len())
            .unwrap_or_default()
    }
    pub(super) fn save(&self) -> Result<(), String> {
        if let Some(file) = Self::file() {
            std::fs::create_dir_all(file.parent().unwrap()).map_err(|_| "不能创建配置目录")?;
            document::save(&file, &serde_json::to_string_pretty(self).unwrap())
                .map_err(|_| "保存 AI 配置失败")?;
        }
        Ok(())
    }
    pub(super) fn profile(&self) -> &Profile {
        &self.profiles[self.provider]
    }
}
