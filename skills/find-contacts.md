---
name: linkedin-contacts
description: Find real LinkedIn profiles (recruiters, HR, engineering managers) via web_search and save verified entries to contacts.md. Use when asked to find LinkedIn contacts for job outreach.
---
# Rules
1. Call `web_search` with `linkedin_only: true` to find real people.
2. Do NOT call `fetch_page` on `linkedin.com` URLs (they block scraping and sit behind login walls) — rely on `web_search` snippets only.
3. NEVER write blank table rows, placeholders, search dorks, or instructions telling the user to search manually.
4. NEVER invent a LinkedIn URL. Copy URLs verbatim from `web_search` results.
5. Use simple plain-text queries (NO `site:`, NO `OR`, NO quotes). Examples:
   - `Sarvam AI technical recruiter India`
   - `Razorpay engineering manager Bangalore`
   - `Flipkart talent acquisition software engineer`

# Steps
1. Call `list_files`, then `read_file` on `contacts.md` if it exists to avoid duplicates.
2. Run `web_search` (`linkedin_only: true`) for 3–5 target companies until you collect **10 real people** whose title/snippet matches Recruiter, HR, Talent Acquisition, or Engineering Manager at that company.
3. Prefer `edit_file` to append new rows to an existing `contacts.md` (or `write_file` if creating it fresh):
   `| Company | Name | Role | LinkedIn URL |`
4. If searches return no matching profiles, report that honestly instead of fabricating rows.