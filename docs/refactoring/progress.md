# Refactoring progress

Rules and module descriptions are in the [plan](README.md). Keep entries to 15 lines. Details belong in the commit.

**Next step:** start M00.

| Module | Status | Commit |
| --- | --- | --- |
| M00–M20 | Not started | |

Status is one of: not started, in progress, verified, integrated.

## Decisions

- 30 December 2026: worktree, local commits, gate pushes and Cerberus handling agreed. See the
  [working agreement](README.md#2-working-agreement).

## Entry format

```text
## MNN, status, date
Changed: what moved, and to which file
Checks: commands and results, including failures and checks not run
Bugs: fixed (commit) or open (file, line, evidence)
Not yet observed: behavior you still need to try in the app
Next: exact next step
```

## Navigation baseline

Recorded in M00: files and lines opened to find the owner of each task. Repeated in M20.

1. Why does a remote ask for sign-in again?
2. Where is the window placed after a tray click?
3. What decides whether an offline file is in conflict?
4. Where is a new provider field added and saved?
5. What happens when Mount all is chosen?
