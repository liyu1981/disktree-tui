# AGENTS.md

## Commit policy

- **Do not commit on your own.** Never run `git commit`, `git commit --amend`, or any equivalent
  operation unless the user explicitly asks you to commit.
- When the user asks for a commit, make **one** commit for that request, then stop. Do not create
  additional commits, do not amend it, and do not continue committing later changes.
- After that commit, return to the default state: **wait for the next explicit commit request.**
- This applies to all agents and subagents working in this repository.
