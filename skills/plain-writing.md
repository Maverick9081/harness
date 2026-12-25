---
name: safe-edit
description: Safely edit existing workspace files with minimal diffs and verification. Use whenever modifying existing code or text files.
---
# Safe Edit
1. Always call `read_file` before modifying an existing file.
2. Prefer `edit_file` with minimal unique `old_text` context; use `write_file` only for new files or full rewrites.
3. Preserve unrelated lines, comments, and formatting.
4. Never write outside the workspace or read/edit secrets like `.env`.
5. After code edits, verify with `run_command` (e.g. `cargo check`, `cargo test`, or `git diff`) before claiming completion. If the user cancels verification, state that clearly.