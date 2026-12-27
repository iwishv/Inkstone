use super::{Library, Record};
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Style {
    Original,
    Gb,
    Ieee,
    Apa,
}
fn author(name: &str, style: Style) -> String {
    let name = name.trim();
    let (family, given) = name.split_once(',').unwrap_or_else(|| {
        name.rsplit_once(' ')
            .map(|(g, f)| (f, g))
            .unwrap_or((name, ""))
    });
    let initials = given
        .split_whitespace()
        .filter_map(|s| s.chars().next())
        .map(|c| c.to_uppercase().to_string())
        .collect::<Vec<_>>();
    if initials.is_empty() {
        return family.into();
    }
    let dotted = format!("{}.", initials.join(". "));
    match style {
        Style::Apa => format!("{family}, {dotted}"),
        Style::Gb => format!("{} {}", family.to_uppercase(), initials.join(" ")),
        _ => format!("{dotted} {family}"),
    }
}
fn entry(record: &Record, style: Style) -> Result<String, String> {
    let Record::Full {
        kind, fields: f, ..
    } = record
    else {
        return Err("旧文献缺少结构化字段，请重新导入 BibTeX".into());
    };
    let get = |k: &str| f.get(k).map(String::as_str).unwrap_or("");
    let mut names = get("author")
        .split(" and ")
        .map(|a| author(a, style))
        .collect::<Vec<_>>();
    let authors = if style == Style::Gb && names.len() > 3 {
        format!(
            "{}, {}",
            names[..3].join(", "),
            if names[0].is_ascii() { "et al" } else { "等" }
        )
    } else if names.len() > 1 && style != Style::Gb {
        let last = names.pop().unwrap();
        let sep = if style == Style::Apa {
            ", & "
        } else if names.len() > 1 {
            ", and "
        } else {
            " and "
        };
        format!("{}{sep}{last}", names.join(", "))
    } else {
        names.join(", ")
    };
    let title = get("title").trim_end_matches('.');
    let year = get("year");
    let journal = get("journal");
    let book = get("booktitle");
    let publisher = get("publisher");
    let venue = [journal, book, publisher]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or("");
    let volume = get("volume");
    let issue = get("number");
    let pages = get("pages").replace("--", "–");
    let doi = get("doi").trim_start_matches("https://doi.org/");
    let mut s = String::new();
    let period = |s: &mut String| {
        if !s.is_empty() && !s.ends_with('.') {
            s.push('.');
        }
    };
    match style {
        Style::Gb => {
            let ty = match kind.as_str() {
                "article" => "J",
                "book" | "inbook" => "M",
                "inproceedings" | "conference" | "proceedings" => "C",
                "phdthesis" | "mastersthesis" => "D",
                "techreport" => "R",
                _ => "Z",
            };
            if !authors.is_empty() {
                s.push_str(&format!("{authors}. "));
            }
            s.push_str(&format!("{title}[{ty}]"));
            if !venue.is_empty() {
                s.push_str(if book.is_empty() { ". " } else { "//" });
                s.push_str(venue);
            }
            if !year.is_empty() {
                s.push_str(&format!(", {year}"));
            }
            if !volume.is_empty() {
                s.push_str(&format!(", {volume}"));
            }
            if !issue.is_empty() {
                s.push_str(&format!("({issue})"));
            }
            if !pages.is_empty() {
                s.push_str(&format!(": {pages}"));
            }
            period(&mut s);
            if !doi.is_empty() {
                s.push_str(&format!(" DOI:{doi}."));
            }
        }
        Style::Ieee => {
            let mut parts = vec![
                authors,
                if kind == "book" {
                    format!("*{title}*")
                } else {
                    format!("“{title}”")
                },
            ];
            if !venue.is_empty() {
                parts.push(format!(
                    "{}*{venue}*",
                    if book.is_empty() { "" } else { "in " }
                ));
            }
            for (label, v) in [
                ("vol. ", volume),
                ("no. ", issue),
                ("pp. ", pages.as_str()),
                ("", year),
                ("doi: ", doi),
            ] {
                if !v.is_empty() {
                    parts.push(format!("{label}{v}"));
                }
            }
            s = parts
                .into_iter()
                .filter(|v| !v.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
                .replace("”,", ",”");
            period(&mut s);
        }
        Style::Apa => {
            let title = if kind == "book" {
                format!("*{title}*")
            } else {
                title.to_owned()
            };
            let anonymous = authors.is_empty();
            s = if anonymous { title.clone() } else { authors };
            period(&mut s);
            if !s.is_empty() {
                s.push(' ');
            }
            s.push_str(&format!(
                "({}).",
                if year.is_empty() { "n.d." } else { year }
            ));
            if !anonymous {
                s.push(' ');
                s.push_str(&title);
            }
            period(&mut s);
            if !venue.is_empty() {
                s.push_str(&if !journal.is_empty() {
                    format!(" *{journal}*")
                } else if !book.is_empty() {
                    format!(" In *{book}*")
                } else {
                    format!(" {venue}")
                });
            }
            if !volume.is_empty() {
                s.push_str(&format!(", *{volume}*"));
            }
            if !issue.is_empty() {
                s.push_str(&format!("({issue})"));
            }
            if !pages.is_empty() {
                s.push_str(&format!(", {pages}"));
            }
            period(&mut s);
            if !doi.is_empty() {
                s.push_str(&format!(" https://doi.org/{doi}"));
            }
        }
        Style::Original => unreachable!(),
    }
    Ok(s)
}
pub(super) fn list(mut keys: Vec<String>, lib: &Library, style: Style) -> Result<String, String> {
    let mut out = String::new();
    if style == Style::Apa {
        keys.sort_by_cached_key(|k| match lib.get(k) {
            Some(Record::Full { fields, .. }) => {
                let field = |v: &str| fields.get(v).map(String::as_str).unwrap_or("");
                let names = field("author")
                    .split(" and ")
                    .map(|a| author(a, style))
                    .collect::<Vec<_>>()
                    .join(" ");
                [
                    if names.is_empty() {
                        field("title")
                    } else {
                        &names
                    }
                    .to_lowercase(),
                    field("year").to_lowercase(),
                    field("title").to_lowercase(),
                ]
            }
            _ => Default::default(),
        });
    }
    for (i, key) in keys.iter().enumerate() {
        let rec = lib.get(key).ok_or_else(|| format!("文献库中缺少 {key}"))?;
        match style {
            Style::Original => out.push_str(&format!("1. **{key}** · {}\n", rec.summary())),
            Style::Apa => out.push_str(&format!("{}\n\n", entry(rec, style)?)),
            _ => out.push_str(&format!("[{}] {}\n\n", i + 1, entry(rec, style)?)),
        }
    }
    Ok(out)
}
