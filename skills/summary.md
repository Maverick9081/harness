---
name: txt-summary
description: Summarize one or more .txt files in the workspace into key points, structure, and action items.
---
# Text File Summary
1. If no exact path is given, call `list_files` to locate `.txt` files.
2. Call `read_file` on the target `.txt` file(s).
3. Output:
   - **Overview** (1–2 sentences)
   - **Key Points** (bullet list)
   - **Action Items / Open Questions** (if any)
4. Do not modify any files unless explicitly asked.