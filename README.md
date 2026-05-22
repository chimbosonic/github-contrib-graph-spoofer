# graph-spoof

A CLI that draws text or art onto a GitHub profile's contribution graph by writing backdated commits, plus a complementary visualizer that renders any local repo's contribution graph in the terminal.

## How it works

GitHub's contribution graph is a 7-row × ~53-week grid where each cell's color comes from the count of commits authored on that day. `graph-spoof` builds an intensity grid from your input (text or an image), maps each lit cell to a date in the target year, and writes the corresponding number of empty commits to the repo you point it at — with `GIT_AUTHOR_DATE`/`GIT_COMMITTER_DATE` set so the commits land on the right day.

Intensity buckets:

| Level | Commits/day | GitHub color  |
| ----- | ----------- | ------------- |
| 0     | 0           | empty         |
| 1     | 1           | lightest      |
| 2     | 4           | light         |
| 3     | 7           | medium        |
| 4     | 10          | darkest       |

GPG signing is actively suppressed (`-c commit.gpgsign=false --no-gpg-sign`) so the tool never touches your signing setup.

## Build

```
cargo build --release
```

The binary lands at `target/release/graph-spoof`.

## Usage

### `spoof` — write commits

```
graph-spoof spoof --repo <PATH> --year <YYYY> (--text <STR> | --image <PATH>) [--invert] [--dry-run]
```

Flags:

- `--repo <PATH>`: an existing git repo to write commits into. Uses the repo's `user.email` / `user.name`.
- `--year <YYYY>`: the calendar year the art should occupy.
- `--text <STR>`: render with the built-in 5×7 pixel font (A–Z, 0–9, space, `. ! -`). Lowercase folds to uppercase, unknown chars render as spaces.
- `--image <PATH>`: PNG or JPEG. Downscaled to 7 rows preserving aspect ratio, then quantized to 5 intensity levels. Dark pixels become lit cells.
- `--invert`: produce the photographic negative — fill the whole year with the darkest intensity and treat your source as a cut-out. Works with both `--text` and `--image`. Note: this means ~10× more commits than the default.
- `--dry-run`: print the plan and an ASCII preview, write nothing.

If the rendered source fits in the target year's ~53 columns, it's centered horizontally. If it's wider, it's anchored at column 0 of the target year and overflows forward into subsequent years — the plan summary shows the year range (e.g. `Plan: ... in 2023–2024.`). Cells that would land before Jan 1 of the target year are dropped.

#### Examples

Dry-run preview of text:

```
graph-spoof spoof --repo /tmp/throwaway --year 2023 --text "HELLO" --dry-run
```

Actually write the art:

```
graph-spoof spoof --repo /tmp/throwaway --year 2023 --text "CHIMBOSONIC"
```

From an image:

```
graph-spoof spoof --repo /tmp/throwaway --year 2024 --image art.png
```

### `visualize` — render a repo's graph

```
graph-spoof visualize --repo <PATH> --year <YYYY> [--author <EMAIL>]
```

Reads `git log` for the year and prints the graph using 24-bit ANSI background colors (the GitHub green ramp). Optionally filter by author email.

```
graph-spoof visualize --repo /tmp/throwaway --year 2023
graph-spoof visualize --repo . --year 2025 --author you@example.com
```

### `purge` — remove spoofed commits for a year

```
graph-spoof purge --repo <PATH> --year <YYYY> [--confirm]
```

Finds commits this tool created (subject starts with `spoof:`) whose author date falls in the given year and rewrites history to drop them. Without `--confirm` it only prints a count — a safety gate against accidental history rewrites. With `--confirm`:

- If every commit in the current branch matches, the branch ref is deleted (the repo becomes empty).
- Otherwise an interactive rebase runs non-interactively with a pre-computed TODO that drops just the matching commits, leaving everything else intact.

Only commits with `spoof:` subjects are ever dropped, so the tool won't touch real commits — even if they happen to fall in the same year.

```
# See what would happen
graph-spoof purge --repo /tmp/throwaway --year 2023

# Actually do it
graph-spoof purge --repo /tmp/throwaway --year 2023 --confirm
```

Since `purge` rewrites history, you'll need to force-push the result if the repo has been pushed already:

```
git -C /tmp/throwaway push --force-with-lease
```

## Getting the art onto your GitHub profile

The tool only writes commits locally. To make them count toward your profile graph:

1. The repo's `user.email` must match a verified email on your GitHub account. Check / set:

   ```
   git -C /path/to/repo config user.email you@example.com
   ```

2. Push the repo to GitHub (it can be a brand-new repo created just for this):

   ```
   git -C /path/to/repo remote add origin git@github.com:you/spoof-canvas.git
   git -C /path/to/repo push -u origin main
   ```

3. For commits to a non-default branch to count, the branch must exist on GitHub and you must be the author. The simplest path is: spoof into an empty repo and push to `main`.

4. If the target year isn't the current rolling 12 months, click the year on your profile to view that year's graph.

## Tips

- Run `--dry-run` first. The ASCII preview shows what GitHub will see.
- A year fits 52–54 columns. "CHIMBOSONIC" with the built-in font is exactly 53 columns wide — it only fits in years whose grid is 53+ weeks. Shorter strings give more horizontal margin.
- The image pipeline resizes to height 7, so make source images already roughly that aspect ratio (e.g. 50×7 or 100×7) for best results.
- Commits are timestamped at noon UTC for determinism.

## Development

```
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Tests do not touch real GPG state — they set `commit.gpgsign=false` in each temp repo as a belt-and-braces.

## Out of scope

- Pushing to a remote.
- Validating the configured email against GitHub's verified-email list.
- Making commits look organic — this is honest spoofing, not impersonation.
- Wiping previously-generated commits (use `git reset` or a dedicated branch).
