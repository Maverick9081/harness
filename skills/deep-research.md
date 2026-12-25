---
name: deep-research
description: Research current news, docs, or technical topics on the web using web_search and fetch_page with cited sources. Use when asked to research, compare, or summarize online information.
---
# Deep Web Research
1. Run 2–3 focused `web_search` calls: include the current year (from the system prompt) in at least one query, and mix one `topic: "news"` search with one general search for readable technical articles. Use `include_domains` ONLY when the user names a specific site/doc source.
2. Call `fetch_page` on 2–3 distinct, readable article/announcement URLs (skip duplicate URLs, index/listing pages, and raw JSON/test-vector specs).
3. Copy URLs verbatim from `web_search` — never invent or guess URLs, report numbers, or access dates. Do not confuse publication dates with report IDs.
4. If a page fails or blocks `fetch_page`, note that explicitly and fall back only to verified snippets.
5. Write a structured report matching the requested depth (overview, latest developments, technical details, open items, and a References list with exact URLs).