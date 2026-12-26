use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
pub(crate) fn directory() -> io::Result<PathBuf> {
    let dir = crate::platform::data_path("Diagnostics")
        .ok_or_else(|| io::Error::other("找不到用户目录"))?;
    crate::platform::private_dir(&dir)?;
    Ok(dir)
}
fn record(dir: &Path, site: &str, trace: &str) -> io::Result<()> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut tmp = tempfile::Builder::new()
        .prefix(&format!("panic-{stamp:024}-"))
        .suffix(".log")
        .tempfile_in(dir)?;
    writeln!(
        tmp,
        "Inkstone {} {} {} unix_ns={stamp}\n{site}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    )?;
    // Only numbered symbol frames. No source paths or panic payload.
    for line in trace
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.contains(['/', '\\'])
                && line
                    .split_once(':')
                    .is_some_and(|(n, _)| n.parse::<u32>().is_ok())
        })
        .take(64)
    {
        writeln!(
            tmp,
            "{}",
            &line[..line.floor_char_boundary(768.min(line.len()))]
        )?;
    }
    tmp.as_file().sync_all()?;
    tmp.keep().map_err(|e| e.error)?;
    let mut logs = fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                n.strip_prefix("panic-")
                    .and_then(|s| s.split_once('-'))
                    .is_some_and(|(stamp, id)| {
                        stamp.len() == 24 && stamp.parse::<u128>().is_ok() && id.ends_with(".log")
                    })
            })
        })
        .collect::<Vec<_>>();
    logs.sort();
    for path in logs.into_iter().rev().skip(10) {
        let _ = fs::remove_file(path);
    }
    Ok(())
}
pub(crate) fn install() {
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Ok(dir) = directory() {
            let site = info
                .location()
                .map(|l| {
                    let file = l.file().rsplit(['/', '\\']).next().unwrap_or("?");
                    format!("{file}:{}:{}", l.line(), l.column())
                })
                .unwrap_or_default();
            let _ = record(
                &dir,
                &site,
                &std::backtrace::Backtrace::force_capture().to_string(),
            );
        }
        old(info);
    }));
}
#[test]
fn retention_and_privacy() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("other.log"), "").unwrap();
    for _ in 0..12 {
        record(
            dir.path(),
            "main.rs:2",
            "  0: inkstone::main\n at /Users/private/file\n 1: C:\\private\\file",
        )
        .unwrap();
    }
    let logs = fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .collect::<Vec<_>>();
    assert_eq!(logs.len(), 11);
    assert!(dir.path().join("other.log").exists());
    for file in logs {
        let text = fs::read_to_string(file.path()).unwrap();
        assert!(!text.contains("private"));
        assert!(text.is_empty() || text.contains("inkstone::main"));
    }
}
