use crate::skills::Skill;
use anyhow::{Context, Result, bail};
use reqwest::{Client, Url, redirect::Policy};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::IsTerminal,
    net::IpAddr,
    path::{Component, Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    fs::{create_dir_all, read_dir, read_to_string, write},
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
    time::timeout,
};

pub fn build_tool_schemas() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": "load_skill",
                "description": "Load full instructions for a skill by name.",
                "parameters": {
                    "type": "object",
                    "properties": { "name": { "type": "string" } },
                    "required": ["name"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "list_files",
                "description": "List files in the workspace (recursive by default; skips .git, target, node_modules, and .env files).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Optional relative subdirectory inside the workspace" },
                        "recursive": { "type": "boolean", "description": "List recursively (default true)" }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Read a file inside the workspace (optionally a 1-indexed line range; returns raw lines without prefixes).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "start_line": { "type": "integer", "description": "Optional 1-indexed start line (inclusive)" },
                        "end_line": { "type": "integer", "description": "Optional 1-indexed end line (inclusive)" }
                    },
                    "required": ["path"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "write_file",
                "description": "Create or overwrite a file inside the workspace.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "content": { "type": "string" }
                    },
                    "required": ["path", "content"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "edit_file",
                "description": "Replace an exact, unique text snippet in a file inside the workspace.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "old_text": { "type": "string", "description": "Exact text to find (must match exactly once)" },
                        "new_text": { "type": "string", "description": "Replacement text" }
                    },
                    "required": ["path", "old_text", "new_text"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "search_code",
                "description": "Search text inside workspace files (skips .git, target, node_modules, .env files, large files, and binary files).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Text to search for" },
                        "path": { "type": "string", "description": "Optional relative file or subdirectory inside the workspace" },
                        "case_insensitive": { "type": "boolean", "description": "Case-insensitive search (default false)" }
                    },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "run_command",
                "description": "Run a shell command in the workspace directory (asks user confirmation).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": { "type": "string", "description": "Shell command to execute" },
                        "timeout_secs": { "type": "integer", "description": "Timeout in seconds (default 30, max 120)" }
                    },
                    "required": ["command"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "web_search",
                "description": "Search the web via Tavily. Use topic=\"news\" and time_range for recent events.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Plain search query" },
                        "topic": { "type": "string", "enum": ["general", "news"], "description": "Search category (default general)" },
                        "time_range": { "type": "string", "enum": ["day", "week", "month", "year"], "description": "Optional recency filter" },
                        "include_domains": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "Optional list of domains to restrict results to"
                        },
                        "linkedin_only": { "type": "boolean", "description": "Restrict results to linkedin.com/in/ profiles" }
                    },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "fetch_page",
                "description": "Fetch a public http/https webpage and return readable text (blocks localhost and private IPs).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "url": { "type": "string", "description": "Full http:// or https:// URL to fetch" }
                    },
                    "required": ["url"]
                }
            }
        }


    ])
}

// executes a given skill with tools
pub async fn execute_tool(
    name: &str,
    args: &str,
    skills: &BTreeMap<String, Skill>,
    auto_yes: bool,
    workspace: &Path,
) -> Result<String> {
    let args: Value = if args.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(args)?
    };
    let client = Client::builder()
        .timeout(Duration::from_secs(120))
        .build()?;

    match name {
        "load_skill" => {
            let name = args["name"].as_str().context("missing name")?;
            Ok(skills.get(name).context("unknown skill")?.body.clone())
        }
        "list_files" => {
            let rel = args["path"].as_str();
            let recursive = args["recursive"].as_bool().unwrap_or(true);
            list_files(workspace, rel, recursive).await
        }
        "read_file" => {
            let rel_path = args["path"].as_str().context("missing path")?;
            let start_line = args["start_line"]
                .as_u64()
                .map(|n| usize::try_from(n).context("invalid start_line"))
                .transpose()?;
            let end_line = args["end_line"]
                .as_u64()
                .map(|n| usize::try_from(n).context("invalid end_line"))
                .transpose()?;
            read_file_range(workspace, rel_path, start_line, end_line).await
        }

        "write_file" => {
            let rel = args["path"].as_str().context("missing path")?;
            let content = args["content"].as_str().context("missing content")?;
            let target = validate_and_resolve_write(workspace, rel).await?;
            if !auto_yes {
                let preview = if tokio::fs::try_exists(&target).await.unwrap_or(false) {
                    match read_to_string(&target).await {
                        Ok(existing) => format_unified_diff(rel, &existing, content),
                        Err(e) => format!("--- a/{rel}\n+++ b/{rel}\n(diff unavailable: {e})"),
                    }
                } else {
                    format_new_file_preview(rel, content)
                };
                println!("\n{preview}");
                if !confirm_action(&format!("Allow write_file to '{rel}'? [y/N]: ")).await? {
                    return Ok("Write cancelled by user.".into());
                }
            }
            if let Some(parent) = target.parent() {
                create_dir_all(parent).await?;
            }
            write(&target, content).await?;
            Ok(format!("Wrote {} bytes to {rel}", content.len()))
        }

        "edit_file" => {
            let rel = args["path"].as_str().context("missing path")?;
            let old_text = args["old_text"].as_str().context("missing old_text")?;
            let new_text = args["new_text"].as_str().context("missing new_text")?;
            edit_file(workspace, rel, old_text, new_text, auto_yes).await
        }

        "search_code" => {
            let query = args["query"].as_str().context("missing query")?;
            let rel = args["path"].as_str();
            let case_insensitive = args["case_insensitive"].as_bool().unwrap_or(false);
            search_code(workspace, query, rel, case_insensitive).await
        }

        "run_command" => {
            let cmd = args["command"].as_str().context("missing command")?;
            let secs = args["timeout_secs"].as_u64().unwrap_or(30).clamp(1, 120);
            run_command(cmd, workspace, secs, auto_yes).await
        }

        "web_search" => {
            let tavily_key = read_to_string(".env")
                .await
                .context("reading .env for TAVILY_API_KEY")?
                .lines()
                .find_map(|l| l.trim().strip_prefix("TAVILY_API_KEY="))
                .context("TAVILY_API_KEY is missing in .env")?
                .trim()
                .trim_matches(['"', '\''])
                .to_string();
            let query = args["query"].as_str().context("missing query")?;
            let topic = args["topic"].as_str();
            let time_range = args["time_range"].as_str();
            let include_domains: Vec<String> = args["include_domains"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let linkedin_only = args["linkedin_only"].as_bool().unwrap_or(false);
            web_search(
                client,
                query,
                &tavily_key,
                topic,
                time_range,
                &include_domains,
                linkedin_only,
            )
            .await
        }

        "fetch_page" => {
            let url = args["url"].as_str().context("missing url")?;
            fetch_page(url).await
        }
        _ => bail!("unknown tool: {name}"),
    }
}

const MAX_LIST_ENTRIES: usize = 200;
const MAX_READ_CHARS: usize = 20_000;
const MAX_SEARCH_FILE_BYTES: u64 = 512 * 1024;
const MAX_SEARCH_MATCHES: usize = 50;
const MAX_SEARCH_LINE_CHARS: usize = 240;
const DIFF_CONTEXT_LINES: usize = 3;
const MAX_DIFF_LINES: usize = 80;
const MAX_NEW_FILE_PREVIEW_LINES: usize = 40;

fn is_secret_path(path: &Path) -> bool {
    path.components().any(|c| match c {
        Component::Normal(name) => {
            let s = name.to_string_lossy();
            s == ".git" || s == ".env" || s.starts_with(".env.")
        }
        _ => false,
    })
}

fn is_ignored_dir(name: &str) -> bool {
    matches!(name, ".git" | "target" | "node_modules")
}

fn format_relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

async fn resolve_search_root(workspace: &Path, rel_opt: Option<&str>) -> Result<PathBuf> {
    match rel_opt.map(str::trim) {
        None | Some("") | Some(".") => Ok(tokio::fs::canonicalize(workspace).await?),
        Some(rel) => validate_and_resolve_write(workspace, rel).await,
    }
}

async fn validate_and_resolve_write(workspace: &Path, rel_path: &str) -> Result<PathBuf> {
    let path = Path::new(rel_path);
    if rel_path.is_empty() || path.is_absolute() {
        return Err(anyhow::anyhow!(
            "Path is outside of  workspace: {}",
            rel_path
        ));
    }
    for component in path.components() {
        if matches!(component, Component::ParentDir) {
            return Err(anyhow::anyhow!("Path is outside workspace: {}", rel_path));
        }
    }
    if is_secret_path(path) {
        return Err(anyhow::anyhow!(
            "Access to protected path is blocked: {}",
            rel_path
        ));
    }
    let root = tokio::fs::canonicalize(workspace).await?;
    let mut existing = root.join(path);
    let mut suffix = Vec::new();
    while tokio::fs::symlink_metadata(&existing).await.is_err() {
        let name = existing.file_name().context("invalid path")?.to_os_string();
        suffix.push(name);
        existing = existing.parent().context("invalid path")?.to_path_buf();
    }
    let mut target = tokio::fs::canonicalize(&existing).await?;
    if !target.starts_with(&root) {
        return Err(anyhow::anyhow!(
            "Symlink is outside workspace: {}",
            rel_path
        ));
    }
    for part in suffix.into_iter().rev() {
        target.push(part);
    }
    if let Ok(rel_target) = target.strip_prefix(&root) {
        if is_secret_path(rel_target) {
            return Err(anyhow::anyhow!(
                "Access to protected path is blocked: {}",
                rel_path
            ));
        }
    }
    Ok(target)
}

async fn list_files(
    workspace: &Path,
    rel_opt: Option<&str>,
    recursive: bool,
) -> Result<String> {
    let root = tokio::fs::canonicalize(workspace).await?;
    let start = resolve_search_root(workspace, rel_opt).await?;
    if !start.is_dir() {
        return Err(anyhow::anyhow!(
            "Path is not a directory: {}",
            format_relative(&root, &start)
        ));
    }

    let mut stack = vec![start];
    let mut out = Vec::new();
    let mut truncated = false;

    'outer: while let Some(dir) = stack.pop() {
        let mut rd = read_dir(&dir).await?;
        let mut entries = Vec::new();
        while let Some(e) = rd.next_entry().await? {
            entries.push(e);
        }
        entries.sort_by_key(|e| e.file_name());

        let mut subdirs = Vec::new();
        for e in entries {
            let name = e.file_name();
            let name_str = name.to_string_lossy();
            if is_secret_path(Path::new(name_str.as_ref())) {
                continue;
            }
            let ft = e.file_type().await?;
            if ft.is_dir() {
                if is_ignored_dir(name_str.as_ref()) {
                    continue;
                }
                if recursive {
                    subdirs.push(e.path());
                } else {
                    out.push(format!("{}/", format_relative(&root, &e.path())));
                    if out.len() >= MAX_LIST_ENTRIES {
                        truncated = true;
                        break 'outer;
                    }
                }
            } else if ft.is_file() {
                out.push(format_relative(&root, &e.path()));
                if out.len() >= MAX_LIST_ENTRIES {
                    truncated = true;
                    break 'outer;
                }
            }
        }
        for d in subdirs.into_iter().rev() {
            stack.push(d);
        }
    }

    if out.is_empty() {
        return Ok("(empty)".into());
    }
    out.sort();
    if truncated {
        out.push(format!(
            "...[truncated at {MAX_LIST_ENTRIES} entries; pass a narrower path or recursive=false]"
        ));
    }
    Ok(out.join("\n"))
}

async fn read_file_range(
    workspace: &Path,
    rel_path: &str,
    start_line: Option<usize>,
    end_line: Option<usize>,
) -> Result<String> {
    let path = validate_and_resolve_write(workspace, rel_path).await?;
    let content = read_to_string(path).await?;

    if start_line.is_none() && end_line.is_none() {
        if content.chars().count() <= MAX_READ_CHARS {
            return Ok(content);
        }
        let head: String = content.chars().take(MAX_READ_CHARS).collect();
        let total_lines = content.lines().count();
        return Ok(format!(
            "{head}\n...[truncated at {MAX_READ_CHARS} chars; file has {total_lines} lines — pass start_line and end_line]"
        ));
    }

    let lines: Vec<&str> = content.lines().collect();
    let total = lines.len();
    if total == 0 {
        return Ok("[empty file]".into());
    }

    let start = start_line.unwrap_or(1);
    if start == 0 {
        return Err(anyhow::anyhow!("start_line must be >= 1"));
    }
    if end_line == Some(0) {
        return Err(anyhow::anyhow!("end_line must be >= 1"));
    }
    let end = end_line.unwrap_or(total);
    if start > end {
        return Err(anyhow::anyhow!(
            "start_line ({start}) must be <= end_line ({end})"
        ));
    }
    if start > total {
        return Err(anyhow::anyhow!(
            "start_line ({start}) exceeds total lines ({total})"
        ));
    }

    let clamped_end = end.min(total);
    let slice = lines[start - 1..clamped_end].join("\n");
    if slice.chars().count() <= MAX_READ_CHARS {
        Ok(format!("[lines {start}-{clamped_end} of {total}]\n{slice}"))
    } else {
        let head: String = slice.chars().take(MAX_READ_CHARS).collect();
        Ok(format!(
            "[lines {start}-{clamped_end} of {total}]\n{head}\n...[truncated at {MAX_READ_CHARS} chars; request a smaller line range]"
        ))
    }
}

async fn search_file_matches(
    root: &Path,
    path: &Path,
    needle: &str,
    case_insensitive: bool,
    matches: &mut Vec<String>,
) -> Result<bool> {
    let meta = tokio::fs::symlink_metadata(path).await?;
    if !meta.file_type().is_file() || meta.len() > MAX_SEARCH_FILE_BYTES {
        return Ok(false);
    }
    let Ok(content) = read_to_string(path).await else {
        return Ok(false);
    };
    let rel_display = format_relative(root, path);
    for (idx, line) in content.lines().enumerate() {
        let hit = if case_insensitive {
            line.to_lowercase().contains(needle)
        } else {
            line.contains(needle)
        };
        if hit {
            let shown = if line.chars().count() > MAX_SEARCH_LINE_CHARS {
                let head: String = line.chars().take(MAX_SEARCH_LINE_CHARS).collect();
                format!("{head}...")
            } else {
                line.to_string()
            };
            matches.push(format!("{rel_display}:{}: {shown}", idx + 1));
            if matches.len() >= MAX_SEARCH_MATCHES {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

async fn search_code(
    workspace: &Path,
    query: &str,
    rel_opt: Option<&str>,
    case_insensitive: bool,
) -> Result<String> {
    if query.is_empty() {
        return Err(anyhow::anyhow!("query must not be empty"));
    }
    let root = tokio::fs::canonicalize(workspace).await?;
    let start = resolve_search_root(workspace, rel_opt).await?;
    let needle = if case_insensitive {
        query.to_lowercase()
    } else {
        query.to_string()
    };

    let mut matches = Vec::new();
    let mut truncated = false;

    if start.is_file() {
        truncated =
            search_file_matches(&root, &start, &needle, case_insensitive, &mut matches).await?;
    } else if start.is_dir() {
        let mut stack = vec![start];
        'outer: while let Some(dir) = stack.pop() {
            let mut rd = read_dir(&dir).await?;
            let mut entries = Vec::new();
            while let Some(e) = rd.next_entry().await? {
                entries.push(e);
            }
            entries.sort_by_key(|e| e.file_name());

            let mut subdirs = Vec::new();
            for e in entries {
                let name = e.file_name();
                let name_str = name.to_string_lossy();
                if is_secret_path(Path::new(name_str.as_ref())) {
                    continue;
                }
                let ft = e.file_type().await?;
                if ft.is_dir() {
                    if !is_ignored_dir(name_str.as_ref()) {
                        subdirs.push(e.path());
                    }
                } else if ft.is_file()
                    && search_file_matches(
                        &root,
                        &e.path(),
                        &needle,
                        case_insensitive,
                        &mut matches,
                    )
                    .await?
                {
                    truncated = true;
                    break 'outer;
                }
            }
            for d in subdirs.into_iter().rev() {
                stack.push(d);
            }
        }
    } else {
        return Err(anyhow::anyhow!(
            "Search path does not exist: {}",
            format_relative(&root, &start)
        ));
    }

    if matches.is_empty() {
        return Ok("No matches found.".into());
    }
    if truncated {
        matches.push(format!(
            "...[truncated at {MAX_SEARCH_MATCHES} matches; refine query or path]"
        ));
    }
    Ok(matches.join("\n"))
}

fn paint(code: &str, text: &str, color: bool) -> String {
    if color {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

fn format_unified_diff(rel: &str, old_content: &str, new_content: &str) -> String {
    let color = std::io::stdout().is_terminal();
    let mut out = vec![
        paint("1", &format!("--- a/{rel}"), color),
        paint("1", &format!("+++ b/{rel}"), color),
    ];

    let old_lines: Vec<&str> = old_content.lines().collect();
    let new_lines: Vec<&str> = new_content.lines().collect();

    let mut prefix = 0;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }

    let mut suffix = 0;
    while suffix < old_lines.len() - prefix
        && suffix < new_lines.len() - prefix
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    if prefix == old_lines.len() && prefix == new_lines.len() {
        if old_content == new_content {
            out.push("(no changes)".into());
        } else {
            out.push("(whitespace/trailing newline change)".into());
        }
        return out.join("\n");
    }

    let old_end = old_lines.len() - suffix;
    let new_end = new_lines.len() - suffix;

    let ctx_start = prefix.saturating_sub(DIFF_CONTEXT_LINES);
    let old_ctx_end = (old_end + DIFF_CONTEXT_LINES).min(old_lines.len());
    let new_ctx_end = (new_end + DIFF_CONTEXT_LINES).min(new_lines.len());

    let old_hunk_len = old_ctx_end - ctx_start;
    let new_hunk_len = new_ctx_end - ctx_start;
    let old_hunk_start = if old_hunk_len == 0 {
        ctx_start
    } else {
        ctx_start + 1
    };
    let new_hunk_start = if new_hunk_len == 0 {
        ctx_start
    } else {
        ctx_start + 1
    };
    out.push(paint(
        "36",
        &format!("@@ -{old_hunk_start},{old_hunk_len} +{new_hunk_start},{new_hunk_len} @@"),
        color,
    ));

    let mut body = Vec::new();
    for (i, line) in old_lines.iter().enumerate().take(prefix).skip(ctx_start) {
        body.push(paint("2", &format!(" {:>4}  {line}", i + 1), color));
    }
    for (i, line) in old_lines.iter().enumerate().take(old_end).skip(prefix) {
        body.push(paint("31", &format!("-{:>4}  {line}", i + 1), color));
    }
    for (i, line) in new_lines.iter().enumerate().take(new_end).skip(prefix) {
        body.push(paint("32", &format!("+{:>4}  {line}", i + 1), color));
    }
    for (offset, line) in old_lines
        .iter()
        .take(old_ctx_end)
        .skip(old_end)
        .enumerate()
    {
        body.push(paint(
            "2",
            &format!(" {:>4}  {line}", new_end + offset + 1),
            color,
        ));
    }

    if body.len() > MAX_DIFF_LINES {
        let remaining = body.len() - MAX_DIFF_LINES;
        out.extend(body.into_iter().take(MAX_DIFF_LINES));
        out.push(paint("2", &format!("... ({remaining} more lines)"), color));
    } else {
        out.extend(body);
    }

    out.join("\n")
}

fn format_new_file_preview(rel: &str, content: &str) -> String {
    let color = std::io::stdout().is_terminal();
    let mut out = vec![
        paint("1", "--- /dev/null", color),
        paint("1", &format!("+++ b/{rel}"), color),
    ];
    let lines: Vec<&str> = content.lines().collect();
    for (i, line) in lines.iter().enumerate().take(MAX_NEW_FILE_PREVIEW_LINES) {
        out.push(paint("32", &format!("+{:>4}  {line}", i + 1), color));
    }
    if lines.len() > MAX_NEW_FILE_PREVIEW_LINES {
        let remaining = lines.len() - MAX_NEW_FILE_PREVIEW_LINES;
        out.push(paint("2", &format!("... ({remaining} more lines)"), color));
    }
    out.join("\n")
}

async fn edit_file(
    workspace: &Path,
    rel: &str,
    old_text: &str,
    new_text: &str,
    auto_yes: bool,
) -> Result<String> {
    if old_text.is_empty() {
        return Err(anyhow::anyhow!("old_text must not be empty"));
    }
    if old_text == new_text {
        return Err(anyhow::anyhow!("old_text and new_text are identical"));
    }
    let target = validate_and_resolve_write(workspace, rel).await?;
    let current = read_to_string(&target).await?;

    let count = current.matches(old_text).count();
    if count == 0 {
        return Err(anyhow::anyhow!("old_text not found in {rel}"));
    }
    if count > 1 {
        return Err(anyhow::anyhow!(
            "old_text matched {count} times in {rel}; provide more surrounding context"
        ));
    }

    let updated = current.replacen(old_text, new_text, 1);
    if !auto_yes {
        println!("\n{}", format_unified_diff(rel, &current, &updated));
        if !confirm_action(&format!("Allow edit_file on '{rel}'? [y/N]: ")).await? {
            return Ok("Edit cancelled by user.".into());
        }
    }

    write(&target, updated).await?;
    Ok(format!(
        "Edited {rel} (replaced {} bytes with {} bytes)",
        old_text.len(),
        new_text.len()
    ))
}

async fn confirm_action(prompt: &str) -> Result<bool> {
    let mut out = tokio::io::stdout();
    out.write_all(prompt.as_bytes()).await?;
    out.flush().await?;
    let mut line = String::new();
    BufReader::new(tokio::io::stdin())
        .read_line(&mut line)
        .await?;
    let ans = line.trim().to_lowercase();
    Ok(ans == "y" || ans == "yes")
}

const SCRUBBED_ENV: &[&str] = &["OPENROUTER_KEY", "TAVILY_API_KEY"];
const MAX_CMD_OUTPUT_CHARS: usize = 8_000;

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let head: String = s.chars().take(max_chars).collect();
        format!("{head}\n...[truncated]")
    }
}

async fn run_command(
    command: &str,
    workspace: &Path,
    timeout_secs: u64,
    auto_yes: bool,
) -> Result<String> {
    if command.trim().is_empty() {
        return Err(anyhow::anyhow!("command must not be empty"));
    }

    if !auto_yes && !confirm_action(&format!("Allow run_command: `{command}`? [y/N]: ")).await? {
        return Ok("Command cancelled by user.".into());
    }

    let mut cmd = Command::new("sh");
    cmd.arg("-c")
        .arg(command)
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    for var in SCRUBBED_ENV {
        cmd.env_remove(var);
    }

    let output = match timeout(Duration::from_secs(timeout_secs), cmd.output()).await {
        Ok(res) => res?,
        Err(_) => {
            return Err(anyhow::anyhow!(
                "command timed out after {timeout_secs}s: {command}"
            ));
        }
    };

    let code = output
        .status
        .code()
        .map(|c| c.to_string())
        .unwrap_or_else(|| "signal".into());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let mut out = format!("exit code: {code}");
    if !stdout.trim().is_empty() {
        out.push_str("\nstdout:\n");
        out.push_str(&truncate_chars(&stdout, MAX_CMD_OUTPUT_CHARS));
    }
    if !stderr.trim().is_empty() {
        out.push_str("\nstderr:\n");
        out.push_str(&truncate_chars(&stderr, MAX_CMD_OUTPUT_CHARS));
    }
    Ok(out)
}

const MAX_SEARCH_CONTENT_CHARS: usize = 600;
const MAX_FETCH_CHARS: usize = 15_000;

async fn web_search(
    client: Client,
    query: &str,
    api_key: &str,
    topic: Option<&str>,
    time_range: Option<&str>,
    include_domains: &[String],
    linkedin_only: bool,
) -> Result<String> {
    let mut body = json!({
        "api_key": api_key,
        "query": query,
        "max_results": 10
    });

    if let Some(t) = topic {
        if !matches!(t, "general" | "news") {
            return Err(anyhow::anyhow!(
                "invalid topic '{t}': expected 'general' or 'news'"
            ));
        }
        body["topic"] = json!(t);
    }

    if let Some(tr) = time_range {
        if !matches!(tr, "day" | "week" | "month" | "year") {
            return Err(anyhow::anyhow!(
                "invalid time_range '{tr}': expected day, week, month, or year"
            ));
        }
        body["time_range"] = json!(tr);
    }

    if !include_domains.is_empty() {
        body["include_domains"] = json!(include_domains);
    } else if linkedin_only {
        body["include_domains"] = json!(["linkedin.com", "in.linkedin.com"]);
    }

    let res: Value = client
        .post("https://api.tavily.com/search")
        .json(&body)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let result = res["results"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter(|item| {
                    !linkedin_only
                        || item["url"]
                            .as_str()
                            .unwrap_or("")
                            .contains("linkedin.com/in/")
                })
                .enumerate()
                .map(|(i, item)| {
                    let snippet = truncate_chars(
                        item["content"].as_str().unwrap_or(""),
                        MAX_SEARCH_CONTENT_CHARS,
                    );
                    format!(
                        "{}. {}\n   URL: {}\n   Content: {}",
                        i + 1,
                        item["title"].as_str().unwrap_or(""),
                        item["url"].as_str().unwrap_or(""),
                        snippet,
                    )
                })
                .collect::<Vec<_>>()
                .join("\n\n")
        })
        .unwrap_or_default();

    if result.is_empty() {
        Ok("No result found.".into())
    } else {
        Ok(result)
    }
}

fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [o0, o1, ..] = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || (o0 == 100 && (64..=127).contains(&o1))
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4() {
                return is_blocked_ip(IpAddr::V4(v4));
            }
            let s0 = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (s0 & 0xfe00) == 0xfc00
                || (s0 & 0xffc0) == 0xfe80
        }
    }
}

fn validate_public_url(raw: &str) -> Result<Url> {
    let parsed = Url::parse(raw).map_err(|e| anyhow::anyhow!("invalid URL '{raw}': {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(anyhow::anyhow!(
            "blocked URL scheme '{}': only http and https are allowed",
            parsed.scheme()
        ));
    }
    let Some(host) = parsed.host_str() else {
        return Err(anyhow::anyhow!("URL missing host: {raw}"));
    };
    let lower = host.to_ascii_lowercase();
    if lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
    {
        return Err(anyhow::anyhow!("blocked local/internal host: {host}"));
    }
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err(anyhow::anyhow!("blocked private/loopback IP: {ip}"));
        }
    }
    Ok(parsed)
}

fn find_closing_tag_end(rest: &str, tag_name: &str) -> Option<usize> {
    let needle = format!("</{tag_name}");
    let nb = needle.as_bytes();
    let rb = rest.as_bytes();
    let mut pos = 0;
    while pos + nb.len() <= rb.len() {
        if rb[pos..pos + nb.len()].eq_ignore_ascii_case(nb) {
            let after = pos + nb.len();
            if after < rb.len() && (rb[after] == b'>' || rb[after].is_ascii_whitespace()) {
                if let Some(gt) = rb[after..].iter().position(|&b| b == b'>') {
                    return Some(after + gt + 1);
                }
                return None;
            }
        }
        pos += 1;
    }
    None
}

fn html_to_text(html: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(html.len().min(max_chars));
    let bytes = html.as_bytes();
    let mut i = 0;
    let mut char_count = 0;
    let mut prev_space = true;

    while i < bytes.len() && char_count < max_chars {
        if bytes[i] == b'<' {
            if html[i..].starts_with("<!--") {
                match html[i + 4..].find("-->") {
                    Some(pos) => {
                        i += 4 + pos + 3;
                        continue;
                    }
                    None => break,
                }
            }
            let Some(rel_end) = html[i..].find('>') else {
                break;
            };
            let tag = html[i + 1..i + rel_end].trim();
            let tag_name = tag
                .split(|c: char| c.is_whitespace() || c == '/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            i += rel_end + 1;

            if matches!(tag_name.as_str(), "script" | "style" | "noscript" | "svg")
                && !tag.ends_with('/')
            {
                match find_closing_tag_end(&html[i..], &tag_name) {
                    Some(end) => {
                        i += end;
                        continue;
                    }
                    None => break,
                }
            }
            if !prev_space {
                out.push(' ');
                prev_space = true;
                char_count += 1;
            }
        } else {
            let ch = html[i..].chars().next().unwrap();
            i += ch.len_utf8();
            if ch.is_whitespace() {
                if !prev_space {
                    out.push(' ');
                    prev_space = true;
                    char_count += 1;
                }
            } else {
                out.push(ch);
                prev_space = false;
                char_count += 1;
            }
        }
    }

    let trimmed = out.trim_end();
    if i < bytes.len() && char_count >= max_chars {
        format!("{trimmed}\n...[truncated]")
    } else {
        trimmed.to_string()
    }
}

async fn fetch_page(url: &str) -> Result<String> {
    let parsed = validate_public_url(url)?;
    let client = Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                return attempt.error("too many redirects");
            }
            if let Err(e) = validate_public_url(attempt.url().as_str()) {
                return attempt.error(e);
            }
            attempt.follow()
        }))
        .build()?;

    let html = client
        .get(parsed)
        .header("User-Agent", "Mozilla/5.0")
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;

    Ok(html_to_text(&html, MAX_FETCH_CHARS))
}
