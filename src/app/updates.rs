use crate::*;
use sha2::{Digest, Sha256};
use std::{fs, io, process::Command};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const SITE: &str = "https://github.com/iwishv/Moyink/releases";
const API: &str = "https://api.github.com/repos/iwishv/Moyink/releases/latest";

#[derive(Default)]
pub(crate) enum Update {
    #[default]
    Idle,
    Checking,
    Current,
    Available(String),
    Downloading,
    Ready(PathBuf, String),
    Verifying,
    Error(String),
}

fn version(s: &str) -> Option<[u32; 3]> {
    let parts: Vec<_> = s
        .split('.')
        .map(str::parse::<u32>)
        .collect::<Result<_, _>>()
        .ok()?;
    let parts: [u32; 3] = parts.try_into().ok()?;
    (format!("{}.{}.{}", parts[0], parts[1], parts[2]) == s).then_some(parts)
}

fn asset(ver: &str, os: &str, arch: &str, appimage: bool) -> Option<String> {
    version(ver)?;
    let kind = match (os, arch) {
        ("macos", "aarch64") => "macOS-arm64.dmg",
        ("macos", "x86_64") => "macOS-x64.dmg",
        ("windows", "x86_64") => "Windows-x64-Setup.exe",
        ("linux", "x86_64") if appimage => "Linux-x64.AppImage",
        ("linux", "x86_64") => "Linux-x64.deb",
        _ => return None,
    };
    Some(format!("Moyink-{ver}-{kind}"))
}

fn curl() -> Command {
    let mut c = Command::new(platform::CURL);
    c.args([
        "-q",
        "-fsSL",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "8",
        "--retry",
        "1",
        "--user-agent",
        concat!("Moyink/", env!("CARGO_PKG_VERSION")),
    ]);
    bib::system_proxy(&mut c);
    c
}

fn metadata(url: &str) -> Result<String, String> {
    let o = curl()
        .args(["--max-time", "20", "--max-filesize", "1048576", url])
        .output()
        .map_err(|e| e.to_string())?;
    if !o.status.success() || o.stdout.len() > 1048576 {
        return Err("无法获取更新，请检查 GitHub 连接".into());
    }
    String::from_utf8(o.stdout).map_err(|e| e.to_string())
}

fn latest(data: &str) -> Result<Update, String> {
    let v: serde_json::Value = serde_json::from_str(data).map_err(|e| e.to_string())?;
    if v["draft"] != false || v["prerelease"] != false {
        return Err("未找到稳定版本".into());
    }
    let tag = v["tag_name"]
        .as_str()
        .and_then(|s| s.strip_prefix('v'))
        .ok_or("缺少版本号")?;
    if version(tag).ok_or("版本号格式错误")? > version(CURRENT).ok_or("当前版本号无效")?
    {
        Ok(Update::Available(tag.to_owned()))
    } else {
        Ok(Update::Current)
    }
}

fn verify(sum: &str, name: &str, reader: &mut impl io::Read) -> Result<(), String> {
    let expected = sum
        .lines()
        .find_map(|s| {
            s.split_once("  ")
                .filter(|(_, n)| *n == name)
                .map(|(h, _)| h)
        })
        .ok_or("校验清单缺少安装包")?;
    let mut hash = Sha256::new();
    io::copy(reader, &mut hash).map_err(|e| e.to_string())?;
    if format!("{:x}", hash.finalize()) != expected {
        return Err("安装包校验失败，已取消更新".into());
    }
    Ok(())
}

fn download(ver: &str) -> Result<Update, String> {
    let name = asset(
        ver,
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::env::var_os("APPIMAGE").is_some(),
    )
    .ok_or("当前架构请前往发布页下载")?;
    let base = format!("{SITE}/download/v{ver}");
    let sum = metadata(&format!("{base}/SHA256SUMS"))?;
    let dir = platform::data_path("updates").ok_or("无法定位更新目录")?;
    platform::private_dir(&dir).map_err(|e| e.to_string())?;
    let existing = dir.join(&name);
    if existing
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 268435456)
        && let Ok(mut f) = fs::File::open(&existing)
        && verify(&sum, &name, &mut f).is_ok()
    {
        return Ok(Update::Ready(existing, sum));
    }
    let temp = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
    let result = curl()
        .args([
            "--max-time",
            "600",
            "--max-filesize",
            "268435456",
            "--output",
        ])
        .arg(temp.path())
        .arg(format!("{base}/{name}"))
        .output()
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err("下载失败，请重试或前往发布页".into());
    }
    verify(
        &sum,
        &name,
        &mut fs::File::open(temp.path()).map_err(|e| e.to_string())?,
    )?;
    let path = dir.join(name);
    temp.persist(&path).map_err(|e| e.to_string())?;
    Ok(Update::Ready(path, sum))
}

fn verify_installer(path: &std::path::Path, sum: &str) -> Result<(), String> {
    if !path
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 268435456)
    {
        return Err("安装包不存在或已变化".into());
    }
    verify(
        sum,
        path.file_name()
            .and_then(|n| n.to_str())
            .ok_or("安装包名称无效")?,
        &mut fs::File::open(path).map_err(|e| e.to_string())?,
    )
}
impl Editor {
    pub(crate) fn check_updates(&mut self, cx: &mut Context<Self>) {
        self.update_task(None, cx);
    }
    fn update_task(&mut self, version: Option<String>, cx: &mut Context<Self>) {
        if matches!(
            self.updates,
            Update::Checking | Update::Downloading | Update::Verifying
        ) {
            return;
        }
        self.updates = if version.is_some() {
            Update::Downloading
        } else {
            Update::Checking
        };
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            match version {
                Some(v) => download(&v),
                None => metadata(API).and_then(|s| latest(&s)),
            }
        });
        cx.spawn(async move |editor, cx| {
            let result = task.await;
            let _ = editor.update(cx, |s, cx| {
                s.updates = result.unwrap_or_else(Update::Error);
                if s.settings.values.auto_download
                    && let Update::Available(v) = &s.updates
                {
                    s.update_task(Some(v.clone()), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn install_update(&mut self, path: PathBuf, sum: String, cx: &mut Context<Self>) {
        self.updates = Update::Verifying;
        cx.notify();
        let check = cx.background_executor().spawn(async move {
            verify_installer(&path, &sum)?;
            Ok::<_, String>((path, sum))
        });
        cx.spawn(async move |editor, cx| {
            let result = check.await;
            let _ = editor.update(cx, |s, cx| {
                match result {
                    Err(e) => s.updates = Update::Error(e),
                    Ok((path, sum)) => {
                        if path.extension().is_some_and(|e| e == "AppImage") {
                            cx.reveal_path(&path);
                        } else {
                            cx.open_with_system(&path);
                        }
                        s.updates = Update::Ready(path, sum);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(crate) fn update_panel(&self, cx: &mut Context<Self>) -> Div {
        let (label, action) = match &self.updates {
            Update::Idle => ("尚未检查".to_string(), "检查更新"),
            Update::Checking => ("正在检查…".into(), ""),
            Update::Current => ("已是最新版本".into(), "重新检查"),
            Update::Available(v) => (format!("{} v{v}", locale::tr("发现新版本")), "下载更新"),
            Update::Downloading => ("正在下载并校验…".into(), ""),
            Update::Verifying => ("正在校验安装包…".into(), ""),
            Update::Ready(p, _) => (
                format!(
                    "{} · {}",
                    locale::tr("已校验"),
                    p.file_name().unwrap().to_string_lossy()
                ),
                if p.extension().is_some_and(|e| e == "AppImage") {
                    "显示安装包"
                } else {
                    "确认并打开安装包"
                },
            ),
            Update::Error(e) => (e.clone(), "重试检查"),
        };
        div()
            .text_sm()
            .flex()
            .flex_col()
            .gap_1()
            .child(format!(
                "{} v{CURRENT} · {}",
                locale::tr("墨页"),
                locale::display(&label)
            ))
            .child(
                div()
                    .flex()
                    .when(!action.is_empty(), |d| {
                        d.child(button(action).on_click(cx.listener(
                            |s, _, _, cx| match &s.updates {
                                Update::Available(v) => s.update_task(Some(v.clone()), cx),
                                Update::Ready(path, sum) => {
                                    s.install_update(path.clone(), sum.clone(), cx)
                                }
                                _ => s.check_updates(cx),
                            },
                        )))
                    })
                    .child(
                        button("发布页 ↗")
                            .on_click(|_, _, cx| cx.open_url(&format!("{SITE}/latest"))),
                    ),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::{Update, asset, latest, verify, version};
    #[test]
    fn stable_tags_and_order() {
        assert!(version("1.10.0") > version("1.9.8"));
        assert!(version("1.0.0/other").is_none());
        assert!(matches!(
            latest(r#"{"tag_name":"v999.1.1","draft":false,"prerelease":false}"#),
            Ok(Update::Available(_))
        ));
        assert!(matches!(
            latest(r#"{"tag_name":"v0.0.0","draft":false,"prerelease":false}"#),
            Ok(Update::Current)
        ));
        assert!(latest(r#"{"tag_name":"v9.0.1","draft":false,"prerelease":true}"#).is_err());
    }
    #[test]
    fn matches_release_names() {
        for (os, arch, portable, suffix) in [
            ("macos", "aarch64", false, "macOS-arm64.dmg"),
            ("macos", "x86_64", false, "macOS-x64.dmg"),
            ("windows", "x86_64", false, "Windows-x64-Setup.exe"),
            ("linux", "x86_64", false, "Linux-x64.deb"),
            ("linux", "x86_64", true, "Linux-x64.AppImage"),
        ] {
            assert_eq!(
                asset("1.2.3", os, arch, portable).unwrap(),
                format!("Moyink-1.2.3-{suffix}")
            );
        }
        assert!(asset("1.0.0", "windows", "x86", false).is_none());
    }
    #[test]
    fn requires_exact_file_and_digest() {
        let sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  file.dmg\n";
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file.dmg");
        std::fs::write(&file, b"abc").unwrap();
        assert!(super::verify_installer(&file, sum).is_ok());
        std::fs::write(&file, b"bad").unwrap();
        assert!(super::verify_installer(&file, sum).is_err());
        assert!(verify(sum, "file.dmg", &mut &b"abc"[..]).is_ok());
        assert!(verify(sum, "file.dmg", &mut &b"bad"[..]).is_err());
        assert!(verify(sum, "other.dmg", &mut &b"abc"[..]).is_err());
    }
}
