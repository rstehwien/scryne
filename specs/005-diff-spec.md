# Spec 005-diff: diff in context

## Goal

A file's Diff shows each change inside the whole file, so the owner reads a change with its surroundings instead of three lines either side.

## Requirements

### R1 Patch

1. The Diff's patch carries every line of both versions of the file: Git's context covers the whole file for the HEAD diff and for the index diff used before the first commit.
2. An untracked file stays a diff against `/dev/null`, every line added.
3. The `+N −M` counts in the Diff header count added and removed lines only, never context lines.

### R2 Collapsed runs

1. In a new Diff, each changed line shows with up to 3 unchanged lines either side. Every longer unchanged run, at the top or bottom of the file or between changes, is one fold row.
2. A fold row opens in place: 20 more lines above, 20 more below, or the whole run. A run of 2 lines or fewer is never folded.

### R3 Switches

1. The Diff header has two switches beside the counts:

   | Switch | Off | On |
   | --- | --- | --- |
   | Whole file | R2's fold rows | every unchanged line shown, no fold rows |
   | Side by side | one column, removed lines before added | the old and new versions in two columns |

2. Both are off when a file panel opens. Each panel keeps its own pair.
3. A diff refresh (save, reload from disk, the Refresh button) keeps both switches. Fold rows opened by hand close again on refresh.
4. Turning Whole file off closes every run, including ones opened by hand.

## Acceptance

- A one-line change in a 500-line tracked file shows that line, 3 neighbours either side, and two fold rows; Whole file shows all 500 lines; Side by side shows two columns.
- After saving the file with Whole file and Side by side on, both are still on.
- An untracked file and a repository with no commits still show their diffs.
