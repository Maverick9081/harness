---
name: safe-edit
description: Safely create or update files in the workspace using read_file before write_file.
---

# Safe Edit
1. If modifying an existing file, always call `read_file` first.
2. Preserve unrelated lines, comments, and formatting.
3. Briefly state the exact changes you plan to make, then call `write_file`.
4. Never write outside the workspace or touch secrets like `.env`.