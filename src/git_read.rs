use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, FixedOffset, NaiveDate};

/// Read commits from a repo whose author dates fall within `year`, optionally
/// filtered by author email. Returns a map of date -> commit count.
pub fn read_commit_dates(
    repo: &Path,
    year: i32,
    author_filter: Option<&str>,
) -> Result<HashMap<NaiveDate, u32>> {
    let since = format!("{year}-01-01T00:00:00+0000");
    let until = format!("{}-01-01T00:00:00+0000", year + 1);
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .arg("log")
        .arg("--all")
        .arg("--pretty=format:%aI%x09%ae")
        .arg(format!("--since={since}"))
        .arg(format!("--until={until}"))
        .output()
        .with_context(|| format!("running git log in {}", repo.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("git log failed: {}", stderr.trim_end());
    }
    let stdout = String::from_utf8(output.stdout).context("git log output is not UTF-8")?;
    let entries = parse_log_entries(&stdout)?;
    Ok(bucket_by_day(&entries, year, author_filter))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LogEntry {
    date: NaiveDate,
    email: String,
}

fn parse_log_entries(s: &str) -> Result<Vec<LogEntry>> {
    let mut out = Vec::new();
    for line in s.lines() {
        if line.is_empty() {
            continue;
        }
        let (iso, email) = line
            .split_once('\t')
            .with_context(|| format!("unexpected git log line: {line:?}"))?;
        let dt = DateTime::<FixedOffset>::parse_from_rfc3339(iso)
            .with_context(|| format!("parsing ISO 8601 date {iso:?}"))?;
        out.push(LogEntry {
            date: dt.date_naive(),
            email: email.to_owned(),
        });
    }
    Ok(out)
}

fn bucket_by_day(
    entries: &[LogEntry],
    year: i32,
    author_filter: Option<&str>,
) -> HashMap<NaiveDate, u32> {
    use chrono::Datelike;
    let mut map: HashMap<NaiveDate, u32> = HashMap::new();
    for entry in entries {
        if entry.date.year() != year {
            continue;
        }
        if let Some(want) = author_filter
            && entry.email != want
        {
            continue;
        }
        *map.entry(entry.date).or_insert(0) += 1;
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn parse_log_entries_basic() {
        let s = "2023-03-15T12:00:00+00:00\tagl@example.com\n\
                 2023-03-15T13:00:00+00:00\tagl@example.com\n\
                 2023-06-01T12:00:00+00:00\tother@example.com\n";
        let entries = parse_log_entries(s).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].date, d(2023, 3, 15));
        assert_eq!(entries[0].email, "agl@example.com");
        assert_eq!(entries[2].email, "other@example.com");
    }

    #[test]
    fn bucket_counts_per_day_within_year() {
        let entries = vec![
            LogEntry {
                date: d(2023, 3, 15),
                email: "a@x".into(),
            },
            LogEntry {
                date: d(2023, 3, 15),
                email: "a@x".into(),
            },
            LogEntry {
                date: d(2023, 6, 1),
                email: "a@x".into(),
            },
            LogEntry {
                date: d(2022, 12, 31),
                email: "a@x".into(),
            }, // out of year
            LogEntry {
                date: d(2024, 1, 1),
                email: "a@x".into(),
            }, // out of year
        ];
        let m = bucket_by_day(&entries, 2023, None);
        assert_eq!(m.get(&d(2023, 3, 15)), Some(&2));
        assert_eq!(m.get(&d(2023, 6, 1)), Some(&1));
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn bucket_filters_by_author() {
        let entries = vec![
            LogEntry {
                date: d(2023, 3, 15),
                email: "a@x".into(),
            },
            LogEntry {
                date: d(2023, 3, 15),
                email: "b@x".into(),
            },
            LogEntry {
                date: d(2023, 3, 16),
                email: "a@x".into(),
            },
        ];
        let m = bucket_by_day(&entries, 2023, Some("a@x"));
        assert_eq!(m.get(&d(2023, 3, 15)), Some(&1));
        assert_eq!(m.get(&d(2023, 3, 16)), Some(&1));
        assert_eq!(m.len(), 2);
    }
}
