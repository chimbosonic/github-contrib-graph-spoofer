use std::collections::HashSet;
use std::fmt::Write as _;
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Datelike, FixedOffset};

const SPOOF_PREFIX: &str = "spoof:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitEntry {
    pub sha: String,
    pub subject: String,
    pub author_year: i32,
}

#[derive(Debug)]
pub struct PurgeReport {
    pub all: Vec<CommitEntry>,
    pub to_drop: Vec<CommitEntry>,
}

impl PurgeReport {
    #[must_use]
    pub fn nothing_to_do(&self) -> bool {
        self.to_drop.is_empty()
    }

    #[must_use]
    pub fn drops_everything(&self) -> bool {
        !self.all.is_empty() && self.to_drop.len() == self.all.len()
    }
}

/// Pure decision: from a list of commits (in chronological order), determine
/// which to drop for a given year. A commit qualifies if its subject starts with
/// `spoof:` AND its author date falls in the target year.
#[must_use]
pub fn classify(commits: &[CommitEntry], year: i32) -> Vec<CommitEntry> {
    commits
        .iter()
        .filter(|c| c.subject.trim_start().starts_with(SPOOF_PREFIX) && c.author_year == year)
        .cloned()
        .collect()
}

pub fn analyze(repo: &Path, year: i32) -> Result<PurgeReport> {
    let all = list_commits(repo)?;
    let to_drop = classify(&all, year);
    Ok(PurgeReport { all, to_drop })
}

pub fn execute(repo: &Path, report: &PurgeReport) -> Result<()> {
    if report.nothing_to_do() {
        return Ok(());
    }

    if report.drops_everything() {
        return wipe_branch(repo);
    }

    let drop_set: HashSet<&str> = report.to_drop.iter().map(|c| c.sha.as_str()).collect();
    let mut todo = String::new();
    for c in &report.all {
        if drop_set.contains(c.sha.as_str()) {
            let _ = writeln!(todo, "# drop {} {}", c.sha, c.subject);
        } else {
            let _ = writeln!(todo, "pick {} {}", c.sha, c.subject);
        }
    }

    let todo_file = tempfile::Builder::new()
        .prefix("graph-spoof-todo-")
        .tempfile()
        .context("creating temp file for rebase todo")?;
    todo_file
        .as_file()
        .write_all(todo.as_bytes())
        .context("writing rebase todo")?;
    let todo_path = todo_file.path().to_path_buf();

    let editor_script = write_editor_script(&todo_path)?;

    let status = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["rebase", "-i", "--root"])
        .env("GIT_SEQUENCE_EDITOR", editor_script.path())
        // Don't let the user's preferred editor pop up to confirm the message of any
        // commits we kept-but-rewrote; we never amend, so /bin/true is safe.
        .env("GIT_EDITOR", "true")
        .status()
        .context("running git rebase -i --root")?;
    if !status.success() {
        bail!(
            "git rebase failed; the repo may be mid-rebase. Run `git -C {} rebase --abort` to recover.",
            repo.display()
        );
    }
    Ok(())
}

fn list_commits(repo: &Path) -> Result<Vec<CommitEntry>> {
    let head = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["rev-parse", "--verify", "HEAD"])
        .output()
        .context("checking HEAD")?;
    if !head.status.success() {
        // No commits at all.
        return Ok(Vec::new());
    }

    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["log", "--reverse", "--format=%H%x09%aI%x09%s"])
        .output()
        .context("running git log")?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        bail!("git log failed: {}", err.trim_end());
    }
    let stdout = String::from_utf8(output.stdout).context("git log output not UTF-8")?;
    parse_log(&stdout)
}

fn parse_log(s: &str) -> Result<Vec<CommitEntry>> {
    let mut out = Vec::new();
    for line in s.lines() {
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(3, '\t');
        let sha = parts
            .next()
            .with_context(|| format!("missing sha in: {line:?}"))?;
        let iso = parts
            .next()
            .with_context(|| format!("missing date in: {line:?}"))?;
        let subject = parts.next().unwrap_or("").to_owned();
        let dt = DateTime::<FixedOffset>::parse_from_rfc3339(iso)
            .with_context(|| format!("parsing date {iso:?}"))?;
        out.push(CommitEntry {
            sha: sha.to_owned(),
            subject,
            author_year: dt.date_naive().year(),
        });
    }
    Ok(out)
}

fn wipe_branch(repo: &Path) -> Result<()> {
    let branch = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["symbolic-ref", "--short", "HEAD"])
        .output()
        .context("getting current branch")?;
    if !branch.status.success() {
        bail!("cannot wipe: HEAD is not on a branch (detached?)");
    }
    let name = String::from_utf8(branch.stdout)
        .context("branch name not UTF-8")?
        .trim()
        .to_owned();
    let status = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["update-ref", "-d", &format!("refs/heads/{name}")])
        .status()
        .context("running git update-ref")?;
    if !status.success() {
        bail!("git update-ref -d refs/heads/{name} failed");
    }
    Ok(())
}

fn write_editor_script(todo_path: &Path) -> Result<tempfile::NamedTempFile> {
    let script = tempfile::Builder::new()
        .prefix("graph-spoof-editor-")
        .suffix(".sh")
        .tempfile()
        .context("creating editor script tempfile")?;
    let body = format!("#!/bin/sh\nexec cp -- \"{}\" \"$1\"\n", todo_path.display());
    script
        .as_file()
        .write_all(body.as_bytes())
        .context("writing editor script body")?;
    let mut perms = script.as_file().metadata()?.permissions();
    perms.set_mode(0o700);
    script.as_file().set_permissions(perms)?;
    Ok(script)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(sha: &str, year: i32, subject: &str) -> CommitEntry {
        CommitEntry {
            sha: sha.to_owned(),
            subject: subject.to_owned(),
            author_year: year,
        }
    }

    #[test]
    fn classify_picks_spoof_in_year() {
        let commits = vec![
            c("a", 2023, "spoof: 2023-01-01 #1"),
            c("b", 2023, "real commit"),
            c("c", 2024, "spoof: 2024-06-01 #1"),
            c("d", 2023, "spoof: 2023-12-31 #4"),
        ];
        let dropped = classify(&commits, 2023);
        let shas: Vec<&str> = dropped.iter().map(|c| c.sha.as_str()).collect();
        assert_eq!(shas, vec!["a", "d"]);
    }

    #[test]
    fn classify_does_not_touch_other_years() {
        let commits = vec![
            c("a", 2023, "spoof: 2023-01-01 #1"),
            c("b", 2024, "spoof: 2024-01-01 #1"),
        ];
        let dropped = classify(&commits, 2025);
        assert!(dropped.is_empty());
    }

    #[test]
    fn classify_ignores_non_spoof_subjects() {
        let commits = vec![
            c("a", 2023, "fix: bug"),
            c("b", 2023, "spoofing around"), // doesn't start with "spoof:"
            c("c", 2023, "  spoof: indented also counts"),
        ];
        let dropped = classify(&commits, 2023);
        let shas: Vec<&str> = dropped.iter().map(|c| c.sha.as_str()).collect();
        assert_eq!(shas, vec!["c"]);
    }

    #[test]
    fn parse_log_reads_three_columns() {
        let s = "abc123\t2023-03-15T12:00:00+00:00\tspoof: 2023-03-15 #1\n\
                 def456\t2024-06-01T12:00:00+00:00\treal commit\n";
        let entries = parse_log(s).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].sha, "abc123");
        assert_eq!(entries[0].author_year, 2023);
        assert_eq!(entries[0].subject, "spoof: 2023-03-15 #1");
        assert_eq!(entries[1].author_year, 2024);
    }

    #[test]
    fn report_helpers() {
        let r = PurgeReport {
            all: vec![c("a", 2023, "spoof: x"), c("b", 2024, "real")],
            to_drop: vec![c("a", 2023, "spoof: x")],
        };
        assert!(!r.nothing_to_do());
        assert!(!r.drops_everything());

        let r2 = PurgeReport {
            all: vec![c("a", 2023, "spoof: x")],
            to_drop: vec![c("a", 2023, "spoof: x")],
        };
        assert!(r2.drops_everything());

        let r3 = PurgeReport {
            all: vec![c("a", 2023, "real")],
            to_drop: vec![],
        };
        assert!(r3.nothing_to_do());
        assert!(!r3.drops_everything());
    }
}
