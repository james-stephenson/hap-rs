# Issue standard

**Status:** adopted by the owner on 2026-12-24. This file belongs to base-template; change it there ([templates.md](templates.md)). Commands that differ by repository (test, lint, live checks) stay in its `CONTRIBUTING.md`.

"Must" is a rule. "Should" is a rule that may be broken when the issue says why.

## 1. The test every issue has to pass

Someone who has only the repository and the issue can do the work and prove it is finished, without asking a question and without reading a chat, a comment or a file on someone's machine.

## 2. Where each fact lives

Each fact has one home. Everything else links to it.

| Fact | Home |
| --- | --- |
| Whether work is open, blocked or done | The issue |
| What is wrong or wanted, and how it is proven done | The issue body |
| The order of work | The pinned roadmap, one per repository, with the label `status` |
| Which phase an item belongs to | The milestone |
| Design that spans several issues | A file in `docs/`, linked from the issue |
| A decision that was made, and why | `docs/decisions.md` |
| Steps that every change follows | `CONTRIBUTING.md` |

A roadmap explains the phases and the design. If it disagrees with an issue about what is open or done, the issue is right. New status columns must not be added to a roadmap, because two copies of a status disagree sooner or later. A copy of an issue body must not be kept in `docs/` for the same reason.

## 3. Types

Every issue has exactly one type label. Choose with the first question that is answered yes.

| Order | Question | Label |
| --- | --- | --- |
| 1 | Does the owner have to choose before anyone can act? | `decision` |
| 2 | Is the output an answer, not a change? | `experiment` |
| 3 | Does the product do something other than what its documentation, its specification or a protocol says? | `bug` |
| 4 | Will a user or a calling tool see a new or different behavior, including speed or output size? | `feature` |
| 5 | Anything else: tests, documentation, dependencies, refactoring, CI, releases | `task` |

Two cases that cause arguments:

- A missing capability is a `feature`, even when its absence is annoying. It is a `bug` only if something promised it.
- A flaky or failing test is a `bug` when the product is at fault and a `task` when only the test is. If that is unknown, it is a `bug` until shown otherwise.

One more label, `status`, belongs only to the pinned status issue. There are no tracking issues for documents: an issue that nothing can close must not exist.

## 4. Other labels

| Label | Meaning | Rule |
| --- | --- | --- |
| `needs-detail` | The issue does not meet section 6 | Work must not start, and no pull request may link it with `Closes #N` or `Refs #N` |
| `blocked` | It cannot start yet | The body names the issue, version, or event under "Depends on". Use `Refs #N` (not `Closes #N`) if a partial change ships while still blocked |
| `deferred` | A choice was made to wait | The body names the condition that reopens it |
| `P1`, `P2`, `P3` | Severity of a bug | Every bug has exactly one; no other type has one |

Severity is about harm, not about order. Order comes from the status issue.

| Severity | Use when |
| --- | --- |
| `P1` | Data loss, a security hole, a crash of the service, or a report of success for something that failed |
| `P2` | A wrong or misleading result, or a feature that cannot be used without a workaround |
| `P3` | Noise, cosmetic faults, or a fault with an easy workaround |

## 5. Titles

- One line of at most 72 characters that makes sense in a list, with no other context. It must not be cut off with an ellipsis.
- No type prefix (`Bug:`), because the label says it.
- No item code (`HP3`, `X1`, `K (W3)`). The issue number is the identifier. A code from an older document goes in the body as `Former ID: HP3`.

| Type | Form | Example |
| --- | --- | --- |
| `bug` | What goes wrong, in the present tense | `git pr reports a push that failed` |
| `feature` | Verb first | `Return a short job result instead of the whole command` |
| `task` | Verb first | `Commit Cargo.lock` |
| `experiment` | A question | `Does Claude Desktop prompt on every read-only call?` |
| `decision` | A question | `Should main require the CI checks?` |

## 6. Ready: what the body must contain

An issue is ready when every section for its type is filled in, as a `##` heading. If a section does not apply, write "None" and the reason. Until then it carries `needs-detail`. The checker reads this table.

| Type | Required sections, in this order |
| --- | --- |
| `bug` | Problem, Observed, Reproduce, Actual, Expected, Cause, Acceptance, Tests, Out of scope, Depends on |
| `feature` | Problem, Proposal, Acceptance, Tests, Out of scope, Depends on |
| `task` | Goal, Scope, Acceptance, Tests, Out of scope, Depends on |
| `experiment` | Question, Informs, Method, Time limit, Acceptance, Depends on |
| `decision` | Question, Options, Recommendation, If nobody answers, Acceptance |

What goes in the sections that are most often weak:

- **Problem.** Who is affected and what it costs them. Not the solution.
- **Observed.** Version or commit, date, operating system, and how often (for example "3 of 5 runs").
- **Reproduce.** Numbered steps, or a test that can be pasted and run. If it cannot be reproduced, say so and list what was tried.
- **Cause.** Starts with "Confirmed" or "Suspected", and names the file and function. A guess is never written as a fact.
- **Proposal.** The behavior, with exact names of parameters, defaults and error messages.
- **Informs.** The issues whose content depends on the answer.
- **Options.** Each with its cost and what is given up.
- **If nobody answers.** What happens by default. A decision never waits without a stated default.

A suggested fix for a bug goes under Cause. Extra sections are allowed after the required ones.

Rules for the whole body:

- It stands alone. A link may add depth, but the acceptance criteria are always in the issue. "See the specification" is not acceptance.
- Later findings are edited into the body. A comment may say what changed, but the body stays correct by itself.
- Links to a file in the repository point to a heading or a commit, not to a whole file.
- It contains no secrets, no personal data, no meeting content and no paths from someone's machine.

## 7. Acceptance criteria

- Each is a checkbox that a person who did not do the work can answer with yes or no.
- Each names something that can be observed: a command and its result, a number with its limit, an error code, a file.
- Each criterion about behavior has a matching entry under Tests.
- At least one says what must still work or must be refused.
- An exact outcome is stated. "Refuses or reports" is two outcomes; choose one.

| Do not write | Write |
| --- | --- |
| Clippy is clean | `cargo clippy --all-targets -- -D warnings` exits 0 |
| Bad input is refused | It returns HTTP 400 with code `invalid_target`, and nothing is written |
| The test is stable under load | It passes 20 of 20 runs while `yes` runs on every core |
| Fixtures are clean | `python scripts/fixtures.py check` exits 0 |
| Works as expected, handles errors, is fast | The result, the error or the number that is meant |

## 8. Size

- One issue is one outcome, closed by one pull request.
- Split it when the title needs "and", when two parts could ship on separate days, or when it is expected to take more than one working session.
- Work that needs several issues is grouped by a milestone. A large issue in a later phase may wait with `needs-detail` and is split before its phase starts.

## 9. Life of an issue

1. **Filed** with a type label and a milestone (`Backlog` when no phase fits). It has `needs-detail` unless it is ready.
2. **Ready** when section 6 is met. `needs-detail` is removed.
3. **Ordered** by adding it to the pinned status issue, see below.
4. **Started** only if it is ready, not blocked, next in order, and not `In progress` already. Whoever starts sets the status `In progress`, see below, and names the branch in a comment, so two sessions do not take the same issue.
5. **Closed** in one of these ways:

| Outcome | How |
| --- | --- |
| Work is merged | The pull request says `Closes #N`, with the real number |
| Work is merged but the issue stays open | The pull request says `Refs #N`, and the issue says what is left. This does not close it |
| Experiment is finished | The result is written into the body, then the issue is closed as completed |
| Decision is made | The pull request that records it in `docs/decisions.md` says `Closes #N`. Nothing else closes it, see below |
| Will not be done, is not a fault, or is replaced | Closed as not planned, with a comment that gives the reason or the replacing number |
| Same as another | Closed as a duplicate of that number |

- **Workarounds and pre-releases do not close a blocked issue.** If a pull request adopts a pre-release (for example, `0.7.0-rc.3`) or partial mitigation while a stable upstream release is still pending, link it with `Refs #N`, keep the `blocked` label, and update the issue body to state what remains before closing.

### Issue status

Every issue has a **status** of GitHub's own, next to open and closed. It shows in the list of issues what is accepted, what is being built and what waits for a review. **Whoever works on an issue keeps it true, and that includes an agent.** It is not a label, and it is not the status issue below.

| Status | Means | Who sets it, and when |
| --- | --- | --- |
| `Backlog` | Filed, and not accepted yet | GitHub, on a new issue and on one that is opened again |
| `Todo` | Accepted, and not started | You, when the owner accepts it, or when work stops and the issue stays open |
| `In progress` | Being built now | **You, before the first change** |
| `In review` | A pull request is ready | GitHub, when a pull request that is not a draft says `Closes #N`. **You, when it says `Refs #N`** |
| `Done` | Finished | GitHub, when the pull request is merged or the issue is closed as completed |
| `Not planned`, `Duplicate` | Closed for that reason | GitHub, from the way it was closed |

`Draft` exists as well, and is not used.

**Set it** with the exact name, capitals included:

```sh
gh api -X PATCH repos/OWNER/NAME/issues/N -f status="In progress" --jq .status.name
```

It prints the new status. `gh issue edit` cannot do this, and `gh issue view` does not show it. A repository may have a script that does it together with the status issue; its `CONTRIBUTING.md` says so.

**Read it**, for one issue and for all that are open:

```sh
gh api repos/OWNER/NAME/issues/N --jq .status.name
gh api "repos/OWNER/NAME/issues?state=open&per_page=100" --paginate \
    --jq '.[] | select(.pull_request | not) | "\(.status.name)  #\(.number) \(.title)"'
```

In the search, `category:started` finds what is in progress or in review, and `category:planned` what is `Todo`.

What to do, step by step:

1. **Start:** set `In progress`, and mark the item in the status issue.
2. **Open the pull request** with `Closes #N`, and look that the issue is `In review`. A draft leaves it `In progress`.
3. **Merge:** look that it is `Done`. With `Refs #N` the issue stays open: set `Todo`, or `In progress` when you go on.
4. **Stop** without finishing: set `Todo`, and say why in a comment. An issue is never `In progress` while nobody builds it.

What to watch for:

- **An open status opens a closed issue again**, and `Done` closes an open one. So read the status before you set one, and let GitHub set the closed ones.
- A pull request that is closed without a merge puts the status back to what it was before.
- An issue that is opened again is `Backlog`, whatever it was before.
- A change of the scope or the milestone gets a comment that says what changed and why.
- The feature is a preview of GitHub and can change. When a command here fails, say so in an issue in base-template, and do not make a label for it.

### The status issue

The pinned issue with the label `status` is the roadmap, written for a person who has one minute. **Its title says where this project is heading**, in the words of its goal: `Roadmap: fireplaces in Apple Home, safely`, and not a phrase that fits every project. It changes when the goal does, and not with each phase. It answers what the goal is, what is being worked on, what is needed from the owner, and what comes next. It has this layout:

```markdown
**Goal:** a HomeKit server that is safe to run and proven with real Apple devices.
**Working on:** #27

## Needs you
### Decisions
- [ ] #20
  - **Recommended:** yes, because it costs nothing and stops a merge with a failing check.
  - **If you do not answer:** nothing changes.

[Open decisions in every repository](https://github.com/issues?q=is%3Aopen+is%3Aissue+label%3Adecision+user%3Ajames-stephenson)

### To do
- #13: pair an iPhone with the example. Phase 4 waits for it.

## The plan
| Phase | When it is done | State |
| --- | --- | --- |
| Phase 3: defects | Only paired controllers get in, and bad input cannot stop the server | **Now** |
| Phase 4: proof on real devices | Pairing and control work with an iPhone | Next |
| Phase 6: housekeeping | The repository describes this fork | Later |

## Now: defects
### Wave 1 — Security and crashes
- [x] #8 (P1)
- [ ] #27 (P1), in progress
  - Fix in `src/runtime/server.rs`; verify live after install.

### Wave 2 — Connections and release checkpoint
- [ ] #22 (P2)
- [ ] **Release & reinstall `v1.2.0`**: run `make_release.py`, install live, verify #27 and #22 via live checks (restart clients only if required).

## Next: proof on real devices
- [ ] #13
  - Needs the owner and an iPhone.

## Later
<details><summary>Phase 6: housekeeping</summary>

- [ ] #18
- [ ] **Release checkpoint**: cut minor release once Phase 6 closes.

</details>

## Done
<details><summary>Phase 1: foundation (`v1.0.0`)</summary>

- [x] #4
- [x] #5

</details>
```

- **Order.** Top to bottom is the order of work. The first box without a tick is what happens next.
- **Boxes.** Every item is a checkbox with **only the number**. GitHub shows the title and the state of an issue in a list by itself, so writing the title makes everybody read it twice. Two things may follow, because GitHub does not show them: the severity of a bug, `(P1)`, and `, in progress`.
- **Notes.** A note goes on an indented line below the item, and only when it says something that the title does not: what it waits for, why it comes first, current file/module anchors (especially after a refactor), budget/baseline constraints, cross-repo dependencies, or what is left. Without such a thing there is no note.
- **Waves.** When a phase spans distinct dependency stages or risk boundaries (for example, test stabilization before behavior changes, or library extraction before downstream wiring), group items into ordered `### Wave N — <outcome>` headings (or bold wave lead-ins) so the sequence and rollback points stay obvious.
- **Release and reinstall checkpoints.** Put an explicit checkpoint at the end of every wave or phase that should ship live (naming the version when known, the release/install command, the live verification checks to run, and any client-restart rule — e.g. restart MCP clients only when `tools_stale` is reported). Keep refactors and renames in separate releases so failures have one likely cause.
- **In progress.** The item being worked on ends with `, in progress`; when nothing is, "Working on" says what the work waits for.
- **Groups.** Items are grouped under `###` headings by wave or by the outcome they lead to.
- **Markers.** Flag blockers and open work clearly right beside or below the item: `needs-detail` (cannot start until acceptance criteria are rewritten), `blocked` (waiting on an upstream issue or release), `deferred`, and cross-repo gates (e.g. `repo#N`). Record owner-only actions in `### To do` and open choices in `### Decisions`.
- **Later.** Each later phase is a folded `<details><summary>Phase N: ...</summary>` list with the name of the milestone, in the order it will be worked, and `Backlog` comes last. Every open issue is in Now, Next or Later, so nothing is forgotten.
- **Done.** Fold completed phases under `## Done` with `<details><summary>Phase N: ... (version)</summary>` so the pinned roadmap keeps release history scannable without cluttering active work.
- **Plan.** One row for each milestone with open issues, except `Backlog`, under the name of the milestone. Mark active work **Now**, the next queued phase **Next**, and later phases **Later**.
- **Needs you.** It comes before the plan. **Decisions** lists every open `decision` with the recommendation and with what happens without an answer, each in one line; the owner answers with a comment on the issue. A decision that was answered but is not recorded yet says **Answered**, and a closed one is removed. **To do** is what only the owner can do, and what waits for it. A part with nothing in it says "None".
- **Nothing else.** How to work is in this file and in `CONTRIBUTING.md`.

**Add an item with the command, and not by hand.** It writes the line in the right form, refuses what does not belong there, and reads the plan again right before it writes, so that nothing of another session is lost. With `homebase-rs` (default; `add` is mutating and requires `confirm=true`):

```json
{"action": "check", "path": ".", "confirm": true, "fields": {"op": "issues", "add": 41, "before": 27}}
{"action": "check", "path": ".", "confirm": true, "fields": {"op": "issues", "add": 41, "after": 27, "note": "Waits for the new phone."}}
{"action": "check", "path": ".", "confirm": true, "fields": {"op": "issues", "add": 41, "under": "Phase 6"}}
```

CLI and Python fallback (also used in CI):

```sh
homebase-cli check issues --add 41 --before 27
python3 .github/check_issues.py --add 41 --before 27
python3 .github/check_issues.py --add 41 --after 27 --note "Waits for the new phone."
python3 .github/check_issues.py --add 41 --under "Phase 6"   # at the end of that list
```

Whoever starts an item marks it, and whoever merges it ticks it. Ticked items stay until their phase is done. The checker reports a box that disagrees with its issue, a title that is written out and an open issue that is missing. Someone who reads the text and not the page, such as an agent, gets the plan with its titles from `github action=check` with `fields: {op: "issues", plan: true}` (or `homebase-cli check issues --plan`; fallback: `python3 .github/check_issues.py --plan`). Every pull request shows that report as a warning, which blocks nothing: bring the plan up to date when you see it.

### Decisions

An answer is not the end of a decision. The issue stays open until the answer is in the repository, so that it cannot be lost.

1. The owner answers in the issue. A comment is enough, and the owner does not close it.
2. Whoever picks it up copies the answer into the body under `## Decision`: the date, the choice in the words of the owner, and any condition.
3. The work that follows is filed as its own issues. If the answer depends on something that nobody has measured ("yes, if it is faster"), an `experiment` is filed that measures it and says which result means yes.
4. A pull request adds the choice, the date, the reason, the condition and `#N` to `docs/decisions.md`, removes the question from any list of open decisions in `docs/`, and says `Closes #N`. Merging it closes the issue.

A decision that was closed without this is opened again. When the result of an experiment settles a condition, the entry in `docs/decisions.md` is updated in the pull request that acts on the result.

### New faults

If work turns up another fault, it is filed as a new issue. It is not added to the scope of the open one. A fault in another repository is filed there.

## 10. Definition of done

The steps that apply to every change live in `CONTRIBUTING.md` and must not be copied into issues. The body holds only what is particular to that issue.

## 11. Security faults in a public repository

In a public repository, a new fault that lets someone bypass authentication, crash the service from the network or read private data is reported through a private security advisory. It becomes a public issue when the fix is released.

## 12. Checking

Locally, use `homebase-rs`'s `github action=check` (`fields: {op: "issues", ...}`) or `homebase-cli check issues` as the default. `.github/check_issues.py` (Python 3 and `gh`) is the implementation used in GitHub Actions and the fallback when `homebase-rs` is not installed. It checks what a program can: the title, the labels, the milestone, the required sections and leftover placeholders. Whether a criterion is any good is still for a person to judge.

With `homebase` (`github action=check`):

```json
{"action": "check", "path": ".", "fields": {"op": "issues", "template": "bug"}}
{"action": "check", "path": ".", "fields": {"op": "issues", "draft": "body.md", "title": "...", "labels": "bug,P2"}}
{"action": "check", "path": ".", "fields": {"op": "issues", "numbers": [12, 13]}}
{"action": "check", "path": ".", "fields": {"op": "issues", "plan": true}}
{"action": "check", "path": ".", "fields": {"op": "issues", "pull_request": true}}
{"action": "check", "path": ".", "confirm": true, "fields": {"op": "issues", "add": 41, "before": 27}}
```

With `homebase-cli` or the Python fallback (and in CI):

```sh
homebase-cli check issues --template bug                                  # an empty body to fill in
homebase-cli check issues --draft body.md --title "..." --labels bug,P2   # before filing: must pass
homebase-cli check issues 12 13                                           # issues that exist
homebase-cli check issues --plan                                          # status issue plan with titles
homebase-cli check issues --pull-request                                  # check PR issue links
homebase-cli check issues                                                 # every open issue, the status issue, and decisions closed without a record

python3 .github/check_issues.py --template bug
python3 .github/check_issues.py --draft body.md --title "..." --labels bug,P2
python3 .github/check_issues.py 12 13
python3 .github/check_issues.py
```

Run it on the draft before filing an issue, and on the issue before starting work on it.

The `conventional` check runs it on every pull request, with the script and the standard from `main`. The description must have one of these, or the check fails:

| The description says | What is required |
| --- | --- |
| `Closes #N` | The issue meets this standard and has neither `needs-detail` nor `blocked` |
| `Closes #N`, for a `decision` | Also: the answer is in the issue under `## Decision`, and `docs/decisions.md` in the pull request names `#N` |
| `Refs #N` | The issue meets this standard and does not have `needs-detail` |
| `Issue: none, <reason>` | A reason. Only for a change too small to describe, such as a typo |

After correcting an issue, run the failed job again; the issue is read each time.

### Before opening or updating a pull request

Run every check below before pushing or opening the pull request. Do not wait for CI to discover a missing section or label:

1. **Pull request description headings.** Include all five exact `##` headings, each non-empty:
   - `## Summary`
   - `## Why`
   - `## Changes`
   - `## Testing`
   - `## Risk and rollback`
2. **Documentation line.** Either change at least one file under `docs/` in the pull request, or include this exact standalone line in the description:
   - `Docs: no state change`
3. **Link type (`Closes #N` vs. `Refs #N`).**
   - Use `Closes #N` **only** when the merge satisfies every acceptance criterion on `#N` and `#N` has neither `needs-detail` nor `blocked`.
   - Use `Refs #N` when the pull request is partial, uses a workaround or pre-release (such as an `-rc` dependency), or leaves work waiting on an external blocker. Do **not** remove `blocked` just to make a `Closes #N` merge pass.
4. **Validate every linked issue first.** `Refs #N` enforces the same issue structure rules as `Closes #N`—it only skips the `blocked` check. Run `github action=check` with `fields: {op: "issues", numbers: [N]}` (or `homebase-cli check issues N`; fallback: `python3 .github/check_issues.py N`) and confirm exit code `0` **before** opening the pull request or re-running the `conventional` job.
5. **Never remove `needs-detail` without passing the checker.** First fill in every required `##` section for the issue's type in the exact order listed in section 6 (for `blocked` issues, `## Depends on` must name the specific issue, version, or external event—never `None`). Only then remove `needs-detail`, and immediately re-run the check on `N`.

## 13. A complete example

Title: `Health output of agw leaves out the write scope`. Labels: `bug`, `P2`.

```markdown
## Problem
A person cannot tell from `agw health --details` whether a gateway is limited to
the sandbox space, so a live test can be pointed at the everyday gateway by mistake.

## Observed
- Version or commit: main on 2026-12-24
- Date and system: 2026-12-24, macOS
- How often: always

## Reproduce
1. Start a gateway with `API_WRITE_SCOPE_SPACES=SANDBOX`.
2. Run `agw health --details`.

## Actual
There is no `write_scope` in the output.

## Expected
`write_scope` is shown with `active` and `spaces`, as `/v1/health/details` returns it.

## Cause
Confirmed: `c_health` in `clients/agw/agw` copies a fixed list of keys, and
`write_scope` is not in it. The server already returns the value.

## Acceptance
- [ ] With a scope set, the output has `write_scope.active: true` and the space keys
- [ ] With no scope, the output has `write_scope.active: false`
- [ ] The other keys in the output are unchanged

## Tests
- Unit test of `c_health` for both states.

## Out of scope
Changing the server response.

## Depends on
None
```
