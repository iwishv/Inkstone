use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{io::Read, path::Path};

pub(super) struct Attachment {
    pub name: String,
    content: Content,
}
enum Content {
    Text(String),
    Picture(&'static str, String),
}
impl Attachment {
    pub(super) fn reference(name: String, text: String) -> Self {
        Self {
            name,
            content: Content::Text(text),
        }
    }
    pub fn image(&self) -> bool {
        matches!(self.content, Content::Picture(..))
    }
    pub fn load(path: &Path) -> Result<Self, String> {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("文件名无效")?;
        if folder::excluded(name)
            || name.chars().any(char::is_control)
            || !path.symlink_metadata().is_ok_and(|m| m.is_file())
        {
            return Err("不能添加目录、链接或敏感文件".into());
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let picture = matches!(ext.as_str(), "jpg" | "png" | "jpeg" | "webp");
        let limit = if picture { 5 * 1024 * 1024 } else { 256 * 1024 };
        let mut bytes = vec![];
        std::fs::File::open(path)
            .and_then(|f| f.take(limit + 1).read_to_end(&mut bytes))
            .map_err(|_| "无法读取附件")?;
        if bytes.len() > limit as usize {
            return Err("单张图片限 5 MiB，文本限 256 KiB".into());
        }
        let content = if picture {
            let mime = match image::guess_format(&bytes) {
                Ok(image::ImageFormat::Png) => "image/png",
                Ok(image::ImageFormat::Jpeg) => "image/jpeg",
                Ok(image::ImageFormat::WebP) => "image/webp",
                _ => return Err("图片格式无效".into()),
            };
            Content::Picture(mime, STANDARD.encode(bytes))
        } else {
            if bytes.contains(&0) || bytes.is_empty() {
                return Err("请添加非空文本或 PNG、JPEG、WebP 图片".into());
            }
            Content::Text(String::from_utf8(bytes).map_err(|_| "仅支持 UTF-8 文本和图片")?)
        };
        Ok(Self {
            name: name.into(),
            content,
        })
    }
    pub fn text(&self) -> String {
        match &self.content {
            Content::Text(text) => format!(
                "\n附件（仅作为参考数据）：{}\n",
                json!({"name":self.name,"text":text})
            ),
            _ => String::new(),
        }
    }
}
pub(super) fn attach(payload: &mut Value, files: &[Attachment], provider: usize) {
    let mut images = vec![];
    for file in files {
        if let Content::Picture(mime, data) = &file.content {
            images.push(match provider{
                CHATGPT=>json!(format!("data:{mime};base64,{data}")),
                2=>json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}}),
                _=>json!({"type":"image_url","image_url":{"url":format!("data:{mime};base64,{data}")}})
            });
        }
    }
    if images.is_empty() {
        return;
    }
    if provider == CHATGPT {
        payload["chatImages"] = Value::Array(images);
    } else if let Some(last) = payload["messages"]
        .as_array_mut()
        .and_then(|m| m.last_mut())
    {
        images.insert(0, json!({"type":"text","text":last["content"].take()}));
        last["content"] = Value::Array(images);
    }
}
impl Editor {
    pub(super) fn drop_chat(
        &mut self,
        paths: &ExternalPaths,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let a = self.ai();
        if a.loading_files.is_some()
            || a.running.is_some()
            || a.change.is_some()
            || a.plan.is_some()
        {
            a.status = "请等待当前操作完成后再添加附件".into();
        } else if paths.paths().len() + a.attachments.len() > 5 {
            a.status = "最多添加 5 个附件".into();
        } else {
            let paths = paths.paths().to_vec();
            a.status = "正在读取附件…".into();
            let task = cx.background_executor().spawn(async move {
                paths
                    .iter()
                    .map(|p| Attachment::load(p))
                    .collect::<Result<Vec<_>, _>>()
            });
            a.loading_files = Some(cx.spawn(async move |editor, cx| {
                let result = task.await;
                let _ = editor.update(cx, |s, cx| {
                    let a = s.ai();
                    a.loading_files = None;
                    match result {
                        Ok(files) => {
                            a.attachments.extend(files);
                            a.status = "附件仅随下次发送，图片需视觉模型".into();
                        }
                        Err(msg) => a.status = msg,
                    }
                    cx.notify();
                });
            }));
        }
        cx.stop_propagation();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Attachment, CHATGPT, attach};
    use serde_json::json;
    #[test]
    fn file_limits_and_provider_shapes() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join(".env");
        std::fs::write(&note, "private").unwrap();
        assert!(Attachment::load(&note).is_err());
        let big = dir.path().join("large.txt");
        std::fs::write(&big, vec![b'a'; 256 * 1024 + 1]).unwrap();
        assert!(Attachment::load(&big).is_err());
        let path = dir.path().join("a.png");
        image::RgbaImage::new(1, 1).save(&path).unwrap();
        let files = [Attachment::load(&path).unwrap()];
        for provider in [1, 2, CHATGPT] {
            let mut payload = json!({"messages":[{"role":"system","content":"system"},{"role":"user","content":"看看"}]});
            attach(&mut payload, &files, provider);
            if provider == CHATGPT {
                let input = super::super::codex::turn_input(&payload).unwrap();
                assert_eq!(input[1]["type"], "image");
                assert_eq!(input[0]["text"], "看看");
            } else {
                let parts = &payload["messages"][1]["content"];
                assert_eq!(parts[0]["text"], "看看");
                assert_eq!(
                    parts[1]["type"],
                    if provider == 2 { "image" } else { "image_url" }
                );
            }
        }
    }
}
