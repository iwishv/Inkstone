use super::*;

use serde::{Deserialize, Serialize};
pub(super) const OPENAI_API: usize = 1;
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
    #[serde(default)]
    prefer_openai_api: Option<bool>,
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
            prefer_openai_api: None,
            legacy_commands: None,
        }
    }
}
impl Config {
    pub(super) fn openai_method(&self) -> usize {
        if !cfg!(any(target_os = "linux", target_os = "macos")) {
            return OPENAI_API;
        }
        if matches!(self.provider, OPENAI_API | CHATGPT) {
            return self.provider;
        }
        if self.prefer_openai_api.unwrap_or_else(|| {
            self.profiles[CHATGPT].models.is_empty() && !self.profiles[OPENAI_API].models.is_empty()
        }) {
            OPENAI_API
        } else {
            CHATGPT
        }
    }
    pub(super) fn use_provider(&mut self, provider: usize) {
        self.prefer_openai_api = Some(self.openai_method() == OPENAI_API);
        self.provider = provider;
        if matches!(provider, OPENAI_API | CHATGPT) {
            self.prefer_openai_api = Some(provider == OPENAI_API);
        }
    }

    pub(super) fn file() -> Option<PathBuf> {
        if cfg!(feature = "layout-test") {
            return None;
        }
        crate::platform::data_path("ai.json")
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

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests {
    use super::{CHATGPT, Config, OPENAI_API};
    #[test]
    fn openai_method_survives_switches_and_old_settings() {
        let mut c = Config::default();
        assert_eq!(c.openai_method(), CHATGPT);
        c.profiles[OPENAI_API].models.push("api".into());
        c.profiles[OPENAI_API].key = true;
        let mut old = serde_json::to_value(&c).unwrap();
        old.as_object_mut().unwrap().remove("prefer_openai_api");
        let mut c: Config = serde_json::from_value(old).unwrap();
        assert_eq!(c.openai_method(), OPENAI_API);
        c.profiles[CHATGPT].models.push("自动".into());
        for i in [OPENAI_API, CHATGPT] {
            c.use_provider(i);
            c.use_provider(2);
            c = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
            assert_eq!(c.openai_method(), i);
            assert!(c.profiles[OPENAI_API].key);
            assert!(!c.profiles[CHATGPT].key);
        }
    }
}
