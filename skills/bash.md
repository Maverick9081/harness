---
name: bash-script
description: Write clean, defensive Bash (.sh) scripts using write_file.
---

# Bash Script Authoring
1. Check existing files with `list_files` (and `read_file` if updating an existing script).
2. Write the `.sh` file via `write_file` using:
   - `#!/usr/bin/env bash`
   - `set -euo pipefail`
   - Argument / usage validation (`--help` or usage message)
   - Quoted variable expansions (`"$var"`) and concise comments.
3. Do not claim you executed the script; tell the user how to run `chmod +x` and test it.