---
name: bash-script
description: Create, update, and verify defensive Bash (.sh) scripts using write_file, edit_file, and run_command. Use when asked to write or modify shell scripts.
---
# Bash Script Authoring
1. Check existing files with `list_files`. If updating an existing script, call `read_file` first and prefer `edit_file` for targeted changes.
2. For new scripts, use `write_file` with:
   - `#!/usr/bin/env bash`
   - `set -euo pipefail`
   - Argument / usage validation (`--help` or usage message)
   - Quoted variable expansions (`"$var"`) and concise comments.
3. Verify syntax with `run_command` (`bash -n <script>`), and mark executable (`chmod +x <script>`) if appropriate.
4. Only report the script as verified if `run_command` returned exit code 0; if the user cancels `run_command`, state that clearly.