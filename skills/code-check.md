---
name: code-check
description: Inspect, edit, and verify code in a repository using list_files, search_code, read_file, edit_file, and run_command.
---

# Code Inspection, Editing, and Verification

Follow this workflow whenever a task asks you to explore, modify, debug, or check code files:

1. **Map the workspace first**
   - Call `list_files` (use `recursive: false` first on large repos, then narrow with `path`).
   - Use `search_code` to locate symbols, error messages, imports, or references before reading whole files.

2. **Read targeted ranges**
   - Use `read_file` with `start_line` and `end_line` around the relevant code so you keep context small and get exact text.
   - `read_file` returns raw lines without line-number prefixes so snippets copy cleanly into `edit_file`.

3. **Make minimal edits**
   - Prefer `edit_file` over `write_file` for existing files.
   - Include only enough surrounding context in `old_text` to match exactly once.
   - Never try to read or edit `.env`, `.env.*`, or `.git` paths.

4. **Verify after editing**
   - Use `run_command` to run the project's relevant check/test command (for example `cargo check`, `cargo test`, `npm test`, `pytest`, or `ruff check`).
   - If a command fails, inspect the reported file and line range with `read_file`, fix the root cause, and re-run the check.

5. **Report clearly**
   - Summarize what files changed, what checks you ran, and whether they passed or failed.
   - Do not claim a build or test passed unless `run_command` exited with code `0`.
