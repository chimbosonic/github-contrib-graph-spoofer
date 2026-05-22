#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod calendar;
mod commits;
mod font;
mod git_read;
mod grid;
mod image_input;
mod purge;

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};

use crate::calendar::YearCalendar;
use crate::commits::{CommitPlan, intensity_to_commits, write_commits};
use crate::font::render_text;
use crate::git_read::read_commit_dates;
use crate::grid::{Grid, ROWS};
use crate::image_input::render_image;

#[derive(Debug, Parser)]
#[command(
    name = "graph-spoof",
    about = "Draw text/art on your GitHub contribution graph, or visualize an existing repo's activity."
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// Write backdated commits to a target repo so its activity renders text or art on the graph.
    Spoof(SpoofArgs),
    /// Read a repo's commit log for a year and render its contribution graph in the terminal.
    Visualize(VisualizeArgs),
    /// Rewrite history to drop commits this tool created for a given year.
    Purge(PurgeArgs),
}

#[derive(Debug, Args)]
struct SpoofArgs {
    /// Path to an existing git repo to write commits into.
    #[arg(long)]
    repo: PathBuf,
    /// Target calendar year (e.g. 2023).
    #[arg(long)]
    year: i32,
    #[command(flatten)]
    source: SourceArgs,
    /// Invert the final graph: fill the whole year and treat the source as a cut-out.
    /// Works with both `--text` and `--image`. Note: this produces ~10x more commits.
    #[arg(long, default_value_t = false)]
    invert: bool,
    /// Print the plan but don't write any commits.
    #[arg(long, default_value_t = false)]
    dry_run: bool,
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
struct SourceArgs {
    /// Text string to render with the built-in 5x7 pixel font.
    #[arg(long)]
    text: Option<String>,
    /// Path to an image file (PNG/JPEG) to downscale and quantize.
    #[arg(long)]
    image: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct VisualizeArgs {
    /// Path to an existing git repo.
    #[arg(long)]
    repo: PathBuf,
    /// Year whose graph to render.
    #[arg(long)]
    year: i32,
    /// Optional author email filter.
    #[arg(long)]
    author: Option<String>,
}

#[derive(Debug, Args)]
struct PurgeArgs {
    /// Path to the git repo to purge.
    #[arg(long)]
    repo: PathBuf,
    /// Year whose spoofed commits to drop.
    #[arg(long)]
    year: i32,
    /// Actually rewrite history. Without this flag, only prints what would be dropped.
    #[arg(long, default_value_t = false)]
    confirm: bool,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match &cli.cmd {
        Cmd::Spoof(args) => run_spoof(args),
        Cmd::Visualize(args) => run_visualize(args),
        Cmd::Purge(args) => run_purge(args),
    }
}

fn run_spoof(args: &SpoofArgs) -> Result<()> {
    let source_grid = match (&args.source.text, &args.source.image) {
        (Some(text), None) => render_text(text),
        (None, Some(path)) => render_image(path)?,
        _ => unreachable!("clap ArgGroup enforces exactly one"),
    };

    let cal = YearCalendar::for_year(args.year);
    let mut placed = place_grid_in_year(&source_grid, &cal);
    if args.invert {
        placed.invert();
    }
    let plan = build_plan(&placed, &cal);

    println!("Preview ({}x{}):", ROWS, placed.weeks);
    println!("{}", placed.ascii_preview());
    let span = year_span(&plan, args.year);
    println!(
        "Plan: {} commits across {} days in {span}.",
        plan.total_commits(),
        plan.entries.len(),
    );

    if args.dry_run {
        println!("--dry-run: no commits written.");
        return Ok(());
    }

    write_commits(&args.repo, &plan)
        .with_context(|| format!("writing commits to {}", args.repo.display()))?;
    println!("Done.");
    Ok(())
}

fn run_purge(args: &PurgeArgs) -> Result<()> {
    let report = purge::analyze(&args.repo, args.year)
        .with_context(|| format!("analyzing {} for year {}", args.repo.display(), args.year))?;

    if report.nothing_to_do() {
        println!(
            "No spoof commits found for {} in {}.",
            args.year,
            args.repo.display()
        );
        return Ok(());
    }

    println!(
        "Found {} spoof commit(s) for {} (out of {} total).",
        report.to_drop.len(),
        args.year,
        report.all.len()
    );
    if report.drops_everything() {
        println!(
            "All commits in the current branch would be dropped — the branch will become empty."
        );
    }

    if !args.confirm {
        println!("Pass --confirm to rewrite history and drop them.");
        return Ok(());
    }

    purge::execute(&args.repo, &report)
        .with_context(|| format!("purging {} for year {}", args.repo.display(), args.year))?;
    println!("Dropped {} commit(s).", report.to_drop.len());
    Ok(())
}

fn run_visualize(args: &VisualizeArgs) -> Result<()> {
    let cal = YearCalendar::for_year(args.year);
    let counts = read_commit_dates(&args.repo, args.year, args.author.as_deref())?;
    let mut g = Grid::new(cal.num_weeks);
    for row in 0..ROWS {
        for col in 0..cal.num_weeks {
            let date = cal.date_at(row, col);
            if !cal.is_in_year(date) {
                continue;
            }
            let n = counts.get(&date).copied().unwrap_or(0);
            g.set(row, col, count_to_intensity(n));
        }
    }
    println!(
        "Contribution graph for {} ({}):",
        args.year,
        args.repo.display()
    );
    print!("{}", g.ansi_render());
    let total: u32 = counts.values().sum();
    println!("Total commits in {}: {}", args.year, total);
    Ok(())
}

#[must_use]
fn count_to_intensity(n: u32) -> u8 {
    match n {
        0 => 0,
        1..=3 => 1,
        4..=6 => 2,
        7..=9 => 3,
        _ => 4,
    }
}

/// Place the source grid on the canvas. If it fits within the year, center it
/// horizontally. If it's wider than the year, extend the canvas forward (into
/// later years) and anchor the source at column 0 of the target year.
fn place_grid_in_year(source: &Grid, cal: &YearCalendar) -> Grid {
    if source.weeks == 0 {
        return Grid::new(cal.num_weeks);
    }
    let (canvas_weeks, start_col) = if source.weeks <= cal.num_weeks {
        (cal.num_weeks, (cal.num_weeks - source.weeks) / 2)
    } else {
        (source.weeks, 0)
    };
    let mut out = Grid::new(canvas_weeks);
    for row in 0..ROWS {
        for col in 0..source.weeks {
            let dest = start_col + col;
            if dest >= canvas_weeks {
                break;
            }
            let v = source.get(row, col);
            if v != 0 {
                out.set(row, dest, v);
            }
        }
    }
    out
}

fn year_span(plan: &CommitPlan, target_year: i32) -> String {
    use chrono::Datelike;
    let max_year = plan
        .entries
        .iter()
        .map(|(d, _)| d.year())
        .max()
        .unwrap_or(target_year);
    if max_year == target_year {
        format!("{target_year}")
    } else {
        format!("{target_year}\u{2013}{max_year}")
    }
}

fn build_plan(placed: &Grid, cal: &YearCalendar) -> CommitPlan {
    use chrono::Datelike;
    let mut entries = Vec::new();
    for col in 0..placed.weeks {
        for row in 0..ROWS {
            let v = placed.get(row, col);
            if v == 0 {
                continue;
            }
            let date = cal.date_at(row, col);
            // Cells before Jan 1 of the target year (the partial first column
            // for years that don't start on Sunday) are not part of the year.
            if date.year() < cal.year {
                continue;
            }
            let count = intensity_to_commits(v);
            if count > 0 {
                entries.push((date, count));
            }
        }
    }
    CommitPlan { entries }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_to_intensity_buckets() {
        assert_eq!(count_to_intensity(0), 0);
        assert_eq!(count_to_intensity(1), 1);
        assert_eq!(count_to_intensity(3), 1);
        assert_eq!(count_to_intensity(4), 2);
        assert_eq!(count_to_intensity(6), 2);
        assert_eq!(count_to_intensity(7), 3);
        assert_eq!(count_to_intensity(9), 3);
        assert_eq!(count_to_intensity(10), 4);
        assert_eq!(count_to_intensity(1000), 4);
    }

    #[test]
    fn build_plan_skips_dates_outside_year() {
        // A grid that's exactly cal.num_weeks wide with a single lit cell at (0,0).
        // For 2024, (0,0) maps to 2023-12-31 (outside the year) and should be skipped.
        let cal = YearCalendar::for_year(2024);
        let mut g = Grid::new(cal.num_weeks);
        g.set(0, 0, 4);
        let plan = build_plan(&g, &cal);
        assert!(
            plan.entries.is_empty(),
            "out-of-year cell should be filtered"
        );
    }

    #[test]
    fn build_plan_includes_in_year_cells() {
        let cal = YearCalendar::for_year(2023);
        let mut g = Grid::new(cal.num_weeks);
        g.set(0, 0, 4); // 2023-01-01
        g.set(3, 10, 2); // 2023-03-15
        let plan = build_plan(&g, &cal);
        assert_eq!(plan.entries.len(), 2);
        assert_eq!(plan.total_commits(), 10 + 4);
    }

    #[test]
    fn place_centers_when_source_fits() {
        let cal = YearCalendar::for_year(2023);
        let mut src = Grid::new(11);
        src.set(0, 0, 4);
        src.set(6, 10, 4);
        let placed = place_grid_in_year(&src, &cal);
        // 2023 has 53 weeks, source is 11 wide -> centered at col (53-11)/2 = 21.
        assert_eq!(placed.weeks, cal.num_weeks);
        assert_eq!(placed.get(0, 21), 4);
        assert_eq!(placed.get(6, 31), 4);
    }

    #[test]
    fn place_extends_canvas_when_source_overflows_year() {
        let cal = YearCalendar::for_year(2023);
        let wide_source = cal.num_weeks + 20;
        let mut src = Grid::new(wide_source);
        src.set(0, 0, 4);
        src.set(0, wide_source - 1, 3);
        let placed = place_grid_in_year(&src, &cal);
        // Canvas extends to source width; source is anchored at col 0.
        assert_eq!(placed.weeks, wide_source);
        assert_eq!(placed.get(0, 0), 4);
        assert_eq!(placed.get(0, wide_source - 1), 3);
    }

    #[test]
    fn build_plan_keeps_dates_overflowing_into_next_year() {
        let cal = YearCalendar::for_year(2023); // 53 weeks
        // Build a placed grid with lit cells at col 0 (2023-01-01) and col 60
        // (2024 territory, since 60*7 days past 2023-01-01 is 2024-02-25).
        let mut g = Grid::new(70);
        g.set(0, 0, 1);
        g.set(0, 60, 4);
        let plan = build_plan(&g, &cal);
        assert_eq!(plan.entries.len(), 2);
        let years: Vec<i32> = plan
            .entries
            .iter()
            .map(|(d, _)| chrono::Datelike::year(d))
            .collect();
        assert!(years.contains(&2023));
        assert!(years.contains(&2024));
    }

    #[test]
    fn year_span_single_year() {
        let cal = YearCalendar::for_year(2023);
        let mut g = Grid::new(cal.num_weeks);
        g.set(0, 0, 4);
        let plan = build_plan(&g, &cal);
        assert_eq!(year_span(&plan, 2023), "2023");
    }

    #[test]
    fn year_span_multi_year() {
        let cal = YearCalendar::for_year(2023);
        let mut g = Grid::new(70);
        g.set(0, 0, 1);
        g.set(0, 60, 4);
        let plan = build_plan(&g, &cal);
        assert_eq!(year_span(&plan, 2023), "2023\u{2013}2024");
    }
}
