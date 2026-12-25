---
name: debug-verify
description: Diagnose bugs, build errors, or failing tests by reproducing root cause first, patching minimally, and re-running verification. Use when asked to fix errors, debug behavior, or verify changes.
---
# Debug & Verify
1. **No fixes without root cause:** run `run_command` to reproduce the exact error and read the full output first.
2. Call `read_file` on the failing code path to trace why it happened (do not guess).
3. Apply the smallest targeted fix via `edit_file`.
4. **No completion claims without fresh evidence:** re-run the failing command/test via `run_command` and report the exact exit code and result.
5. If 2–3 targeted fixes fail, stop patching and explain the underlying design issue to the user.