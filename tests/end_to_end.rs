#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::process::Command;

use assert_cmd::Command as TestCommand;
use predicates::prelude::PredicateBooleanExt;
use predicates::str::contains;
use tempfile::TempDir;

fn init_repo(dir: &Path) {
    let run = |args: &[&str]| {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    };
    run(&["init", "-q", "-b", "main"]);
    run(&["config", "user.email", "spoof-test@example.com"]);
    run(&["config", "user.name", "Spoof Test"]);
    // Keep tests independent of host GPG config.
    run(&["config", "commit.gpgsign", "false"]);
}

fn commit_count(dir: &Path) -> usize {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-list", "--all", "--count"])
        .output()
        .unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

#[test]
fn spoof_then_visualize_round_trip() {
    let dir = TempDir::new().unwrap();
    init_repo(dir.path());

    TestCommand::cargo_bin("graph-spoof")
        .unwrap()
        .args(["spoof", "--repo"])
        .arg(dir.path())
        .args(["--year", "2023", "--text", "HI"])
        .assert()
        .success()
        .stdout(contains("Plan:").and(contains("Done.")));

    // "HI" = 11 cols wide. H has 19 lit pixels in 5x7, I has 11 lit pixels in 5x7 -> 30 lit pixels.
    // Each lit pixel = intensity 4 = 10 commits -> 300 commits max.
    let total = commit_count(dir.path());
    assert!(total > 0, "expected commits to be created");
    assert!(
        total <= 30 * 10,
        "expected at most 300 commits, got {total}"
    );

    // Now visualize and confirm it sees commits in 2023.
    let out = TestCommand::cargo_bin("graph-spoof")
        .unwrap()
        .args(["visualize", "--repo"])
        .arg(dir.path())
        .args(["--year", "2023"])
        .assert()
        .success();
    let stdout = String::from_utf8(out.get_output().stdout.clone()).unwrap();
    assert!(
        stdout.contains(&format!("Total commits in 2023: {total}")),
        "visualize total should match git log; got stdout=\n{stdout}"
    );
}

#[test]
fn dry_run_creates_no_commits() {
    let dir = TempDir::new().unwrap();
    init_repo(dir.path());

    TestCommand::cargo_bin("graph-spoof")
        .unwrap()
        .args(["spoof", "--repo"])
        .arg(dir.path())
        .args(["--year", "2023", "--text", "HI", "--dry-run"])
        .assert()
        .success()
        .stdout(contains("--dry-run: no commits written."));

    assert_eq!(commit_count(dir.path()), 0);
}

#[test]
fn purge_without_confirm_changes_nothing() {
    let dir = TempDir::new().unwrap();
    init_repo(dir.path());

    TestCommand::cargo_bin("graph-spoof")
        .unwrap()
        .args(["spoof", "--repo"])
        .arg(dir.path())
        .args(["--year", "2023", "--text", "HI"])
        .assert()
        .success();

    let before = commit_count(dir.path());
    assert!(before > 0);

    TestCommand::cargo_bin("graph-spoof")
        .unwrap()
        .args(["purge", "--repo"])
        .arg(dir.path())
        .args(["--year", "2023"])
        .assert()
        .success()
        .stdout(contains("Pass --confirm"));

    assert_eq!(
        commit_count(dir.path()),
        before,
        "no commits should be dropped"
    );
}

#[test]
fn purge_with_confirm_wipes_year_only_repo() {
    let dir = TempDir::new().unwrap();
    init_repo(dir.path());

    TestCommand::cargo_bin("graph-spoof")
        .unwrap()
        .args(["spoof", "--repo"])
        .arg(dir.path())
        .args(["--year", "2023", "--text", "HI"])
        .assert()
        .success();
    assert!(commit_count(dir.path()) > 0);

    TestCommand::cargo_bin("graph-spoof")
        .unwrap()
        .args(["purge", "--repo"])
        .arg(dir.path())
        .args(["--year", "2023", "--confirm"])
        .assert()
        .success()
        .stdout(contains("Dropped"));

    assert_eq!(
        commit_count(dir.path()),
        0,
        "all spoof commits should be gone"
    );
}

#[test]
fn purge_preserves_other_year_commits() {
    let dir = TempDir::new().unwrap();
    init_repo(dir.path());

    // Spoof both years.
    TestCommand::cargo_bin("graph-spoof")
        .unwrap()
        .args(["spoof", "--repo"])
        .arg(dir.path())
        .args(["--year", "2023", "--text", "A"])
        .assert()
        .success();
    let after_2023 = commit_count(dir.path());

    TestCommand::cargo_bin("graph-spoof")
        .unwrap()
        .args(["spoof", "--repo"])
        .arg(dir.path())
        .args(["--year", "2024", "--text", "B"])
        .assert()
        .success();
    let after_both = commit_count(dir.path());
    assert!(after_both > after_2023);

    // Purge 2024.
    TestCommand::cargo_bin("graph-spoof")
        .unwrap()
        .args(["purge", "--repo"])
        .arg(dir.path())
        .args(["--year", "2024", "--confirm"])
        .assert()
        .success();

    assert_eq!(
        commit_count(dir.path()),
        after_2023,
        "should keep exactly the 2023 commits"
    );

    // And visualize confirms 2024 is empty, 2023 still has activity.
    let out_2024 = TestCommand::cargo_bin("graph-spoof")
        .unwrap()
        .args(["visualize", "--repo"])
        .arg(dir.path())
        .args(["--year", "2024"])
        .assert()
        .success();
    let s = String::from_utf8(out_2024.get_output().stdout.clone()).unwrap();
    assert!(s.contains("Total commits in 2024: 0"));

    let out_2023 = TestCommand::cargo_bin("graph-spoof")
        .unwrap()
        .args(["visualize", "--repo"])
        .arg(dir.path())
        .args(["--year", "2023"])
        .assert()
        .success();
    let s = String::from_utf8(out_2023.get_output().stdout.clone()).unwrap();
    assert!(s.contains(&format!("Total commits in 2023: {after_2023}")));
}

#[test]
fn purge_with_no_matching_commits_is_noop() {
    let dir = TempDir::new().unwrap();
    init_repo(dir.path());
    // No commits at all.
    TestCommand::cargo_bin("graph-spoof")
        .unwrap()
        .args(["purge", "--repo"])
        .arg(dir.path())
        .args(["--year", "2023", "--confirm"])
        .assert()
        .success()
        .stdout(contains("No spoof commits found"));
}

#[test]
fn long_text_overflows_into_next_year() {
    let dir = TempDir::new().unwrap();
    init_repo(dir.path());

    // 10 chars * (5 + 1 kern) - 1 = 59 cols, wider than 2023's 53 weeks. Should overflow into 2024.
    TestCommand::cargo_bin("graph-spoof")
        .unwrap()
        .args(["spoof", "--repo"])
        .arg(dir.path())
        .args(["--year", "2023", "--text", "OVERFLOWED"])
        .assert()
        .success()
        .stdout(contains("2023\u{2013}2024"));

    // Verify commits exist in both years via git log.
    let in_2023 = Command::new("git")
        .arg("-C")
        .arg(dir.path())
        .args([
            "rev-list",
            "--all",
            "--count",
            "--since=2023-01-01T00:00:00+0000",
            "--until=2024-01-01T00:00:00+0000",
        ])
        .output()
        .unwrap();
    let in_2024 = Command::new("git")
        .arg("-C")
        .arg(dir.path())
        .args([
            "rev-list",
            "--all",
            "--count",
            "--since=2024-01-01T00:00:00+0000",
            "--until=2025-01-01T00:00:00+0000",
        ])
        .output()
        .unwrap();
    let n_2023: u32 = String::from_utf8(in_2023.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let n_2024: u32 = String::from_utf8(in_2024.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(n_2023 > 0, "expected some 2023 commits, got {n_2023}");
    assert!(
        n_2024 > 0,
        "expected overflow into 2024, got {n_2024} commits there"
    );
}

#[test]
fn invalid_repo_path_errors_cleanly() {
    let dir = TempDir::new().unwrap();
    // dir exists but is not a git repo.

    TestCommand::cargo_bin("graph-spoof")
        .unwrap()
        .args(["spoof", "--repo"])
        .arg(dir.path())
        .args(["--year", "2023", "--text", "HI"])
        .assert()
        .failure()
        .stderr(contains("not a git repository"));
}
