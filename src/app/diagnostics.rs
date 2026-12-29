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
        "Moyink {} {} {} unix_ns={stamp}\n{site}",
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
    for path in reports(dir)?.into_iter().skip(10) {
        let _ = fs::remove_file(path);
    }
    Ok(())
}
fn reports(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut logs = fs::read_dir(dir)?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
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
    logs.sort_by(|a, b| b.cmp(a));
    Ok(logs)
}
fn locations(dir: &Path) -> io::Result<Vec<String>> {
    use std::io::{BufRead, BufReader, Read};
    Ok(reports(dir)?
        .into_iter()
        .take(10)
        .map(|p| {
            let site = fs::File::open(p)
                .ok()
                .and_then(|f| BufReader::new(f.take(1024)).lines().nth(1)?.ok());
            site.filter(|s| {
                let Some((file, position)) = s.split_once(':') else {
                    return false;
                };
                file.ends_with(".rs")
                    && file
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
                    && position.split(':').all(|n| n.parse::<u32>().is_ok())
            })
            .unwrap_or_else(|| "—".into())
        })
        .collect())
}

pub(crate) fn summary(timing: &crate::settings::Timing) -> String {
    use crate::locale::tr;
    let mut lines = vec![format!(
        "Moyink {} · {} / {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    )];
    if let Some((avg, p95)) = timing.summary() {
        lines.push(format!(
            "{}: {avg:.1} ms · P95 {p95:.1} ms",
            tr("正文预绘制")
        ));
    }
    lines.push(format!(
        "{}: {:.1} ms · {} / {}: {} / {}",
        tr("最近解析"),
        timing.parse.as_secs_f64() * 1000.,
        tr("局部"),
        tr("全量"),
        timing.local,
        timing.full
    ));
    let drafts = crate::platform::data_path("Recovery")
        .and_then(|dir| fs::read_dir(dir).ok())
        .map_or(0, |entries| {
            entries
                .flatten()
                .filter(|e| {
                    e.file_type().is_ok_and(|t| t.is_file())
                        && e.file_name().to_string_lossy().starts_with("note-")
                        && e.path().extension().is_some_and(|e| e == "json")
                })
                .count()
        });
    lines.push(format!("{}: {drafts}", tr("本地草稿（含编辑中）")));
    lines.extend(timing.recent_events());
    match directory().and_then(|p| locations(&p)) {
        Ok(sites) => {
            lines.push(format!("{}: {}", tr("崩溃记录（新到旧）"), sites.len()));
            lines.extend(
                sites
                    .into_iter()
                    .enumerate()
                    .map(|(i, site)| format!("{} · {site}", i + 1)),
            );
        }
        Err(_) => lines.push(tr("诊断目录不可用").into()),
    }
    lines.join("\n")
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
            "  0: moyink::main\n at /Users/private/file\n 1: C:\\private\\file",
        )
        .unwrap();
    }
    let logs = fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .collect::<Vec<_>>();
    assert_eq!(logs.len(), 11);
    assert!(dir.path().join("other.log").exists());
    assert_eq!(locations(dir.path()).unwrap(), vec!["main.rs:2"; 10]);
    for file in logs {
        let text = fs::read_to_string(file.path()).unwrap();
        assert!(!text.contains("private"));
        assert!(text.is_empty() || text.contains("moyink::main"));
    }
    record(dir.path(), "/Users/private/file.rs:32", "").unwrap();
    assert!(!locations(dir.path()).unwrap().join("").contains("private"));
}
