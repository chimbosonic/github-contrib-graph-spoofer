use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use chrono::NaiveDate;

/// Map intensity 0..=4 to a commit count that lands inside each GitHub bucket.
#[must_use]
pub fn intensity_to_commits(level: u8) -> u32 {
    match level {
        0 => 0,
        1 => 1,
        2 => 4,
        3 => 7,
        _ => 10,
    }
}

#[derive(Debug, Clone)]
pub struct CommitPlan {
    pub entries: Vec<(NaiveDate, u32)>,
}

impl CommitPlan {
    #[must_use]
    pub fn total_commits(&self) -> u32 {
        self.entries.iter().map(|(_, n)| n).sum()
    }
}

pub fn write_commits(repo: &Path, plan: &CommitPlan) -> Result<()> {
    ensure_repo(repo)?;
    for (date, count) in &plan.entries {
        for n in 1..=*count {
            let stamp = format!("{} 12:00:00 +0000", date.format("%Y-%m-%d"));
            let message = format!("spoof: {date} #{n}");
            // `-c commit.gpgsign=false` overrides any global setting so we never sign,
            // and `--no-gpg-sign` belt-and-braces it for git versions that ignore the override.
            let output = Command::new("git")
                .arg("-C")
                .arg(repo)
                .arg("-c")
                .arg("commit.gpgsign=false")
                .arg("commit")
                .arg("--no-gpg-sign")
                .arg("--allow-empty")
                .arg("--no-edit")
                .arg("-m")
                .arg(&message)
                .env("GIT_AUTHOR_DATE", &stamp)
                .env("GIT_COMMITTER_DATE", &stamp)
                .output()
                .with_context(|| format!("running git commit for {date} #{n}"))?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                bail!("git commit failed for {date} #{n}: {}", stderr.trim_end());
            }
        }
    }
    Ok(())
}

fn ensure_repo(repo: &Path) -> Result<()> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .arg("rev-parse")
        .arg("--git-dir")
        .output()
        .with_context(|| format!("running git rev-parse in {}", repo.display()))?;
    if !output.status.success() {
        bail!("{} is not a git repository", repo.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intensity_mapping() {
        assert_eq!(intensity_to_commits(0), 0);
        assert_eq!(intensity_to_commits(1), 1);
        assert_eq!(intensity_to_commits(2), 4);
        assert_eq!(intensity_to_commits(3), 7);
        assert_eq!(intensity_to_commits(4), 10);
        // Out-of-range clamps to max.
        assert_eq!(intensity_to_commits(99), 10);
    }

    #[test]
    fn plan_total_sums_counts() {
        let plan = CommitPlan {
            entries: vec![
                (NaiveDate::from_ymd_opt(2023, 1, 1).unwrap(), 1),
                (NaiveDate::from_ymd_opt(2023, 6, 1).unwrap(), 4),
                (NaiveDate::from_ymd_opt(2023, 12, 31).unwrap(), 10),
            ],
        };
        assert_eq!(plan.total_commits(), 15);
    }
}
