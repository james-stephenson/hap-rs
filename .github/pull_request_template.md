<!--
Title: a Conventional Commits header for the whole change, e.g. `feat(api): add the status call`.
It becomes the squash-merge commit. Branch: `<type>/<kebab-case>`. Every section below must be filled in;
the `conventional` check fails on an empty one.
The title decides the next version: `feat` for a feature, `!` before the colon for a breaking change (docs/releases.md).
-->

## Summary

<!-- What this PR does, in two or three sentences. End with the issue: `Closes #N`, or `Refs #N` when it stays open,
or `Issue: none, <reason>`. The `conventional` check fails without one (docs/issues.md). -->

## Why

<!-- The problem or need behind it, and why this approach. -->

## Changes

<!-- Grouped by type (Features, Fixes, ...), one line per commit; call out breaking changes. -->

## Files

<!-- `git diff --stat` summary. -->

## Testing

<!-- Commands run and their results, plus any manual checks. For documentation and checks: "Standards only, no suite". -->

## Risk and rollback

<!-- What could go wrong, who or what is affected, and how to undo it (revert the merge). -->

## Checklist

- [ ] Branch name, title and every commit follow Conventional Commits
- [ ] README and docs/ updated where behavior changed
