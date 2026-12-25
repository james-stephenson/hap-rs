# Templates

A repository follows a template, and a template can follow another one. This file belongs to base-template; change it there.

```
base-template             issues, plans, commits, pull requests, versions, releases
├── rust-template         and what every Rust project needs
└── python-template       and what every Python project needs
```

GitHub copies a template once and keeps no link. The link is `.github/template.toml`, which names the template and the version that was taken, and `.github/template.lock.json`, which has a checksum of everything that belongs to it.

## Kinds of files

| Kind | Example | In a repository below |
| --- | --- | --- |
| `owned` | `docs/issues.md`, the hooks, the release workflow | The same everywhere. An edit fails the pull request |
| `sections` | `CONTRIBUTING.md` | Only the part between the marks of the template is replaced. Write your own text outside of it |
| `starter` | `docs/roadmap.md` | Copied once, then yours |

When two templates have the same file, the nearest one wins.

## Improve something everywhere

1. Change the file in the template it belongs to; the lock file names it. Merge that pull request.
2. Release the template: **Actions**, **Release**, **Run workflow**.
3. `python3 .github/template.py update --all` opens a pull request in every repository directly below it. Their own checks run, and you merge them.
4. For a template below, repeat steps 2 and 3. So each level is tested before it reaches the next.

`python3 .github/template.py status` shows who is behind. `update` works in a temporary clone, never in a folder that someone uses, and `--dry-run` only shows what would change.

## Start a repository

```sh
gh repo create OWNER/NAME --private --template OWNER/TEMPLATE --clone && cd NAME
python3 .github/template.py start
python3 .github/setup_repo.py --apply
```

`start` turns the copy of a template into a repository below it. `setup_repo.py` makes the settings, labels, milestones and the status issue, which GitHub does not copy.

## Give an existing repository a template

`python3 .github/template.py update NAME --parent TEMPLATE` opens a pull request. Look at it with care: it replaces the files the template owns, and adds the parts of the template below your own text, where it can say something twice.

## When a repository has to differ

- What a repository adds goes in the scripts that the workflows call when they exist: `scripts/check-pull-request.sh`, `scripts/release-version.sh`, `scripts/release-files.sh`, `scripts/release-targets.txt`, `scripts/release-image.sh` and `scripts/check-image.sh`.
- A file that really has to be another one is named with the reason, and is then left alone by `check` and `update`:

  ```toml
  [exceptions]
  ".github/workflows/ci.yml" = "follows the newest stable Rust, see docs/decisions.md"
  ```

- When two repositories have the same exception, the template should probably change.
