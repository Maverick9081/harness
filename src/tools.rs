use crate::skills::Skill;
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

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
                "description": "List files in the current workspace.",
                "parameters": { "type": "object", "properties": {} }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Read a file inside the workspace.",
                "parameters": {
                    "type": "object",
                    "properties": { "path": { "type": "string" } },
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
        }
    ])
}

// executes a given skill with tools
pub async fn execute_tool(
    name: &str,
    args: &str,
    skills: &BTreeMap<String, Skill>,
    auto_yes: bool,
) -> Result<String> {
    let args: Value = if args.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(args)?
    };

    match name {
        "load_skill" => {
            let name = args["name"].as_str().context("missing name")?;
            Ok(skills.get(name).context("unknown skill")?.body.clone())
        }
        "list_files" => {
            let mut rd = tokio::fs::read_dir(".").await?;
            let mut out = Vec::new();
            while let Some(e) = rd.next_entry().await? {
                out.push(e.file_name().to_string_lossy().into_owned());
            }
            out.sort();
            Ok(out.join("\n"))
        }
        "read_file" => {
            let rel_path = args["path"].as_str().context("missing path")?;
            let path = validate_and_resolve_write(Path::new("."), rel_path).await?;
            Ok(tokio::fs::read_to_string(path).await?)
        }

        "write_file" => {
            let rel = args["path"].as_str().context("missing path")?;
            let content = args["content"].as_str().context("missing content")?;
            let target = validate_and_resolve_write(Path::new("."), rel).await?;
            if !auto_yes && !confirm_write(rel).await? {
                return Ok("Write cancelled by user.".into());
            }
            if let Some(parent) = target.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            tokio::fs::write(&target, content).await?;
            Ok(format!("Wrote {} bytes to {rel}", content.len()))
        }
        _ => bail!("unknown tool: {name}"),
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
    Ok(target)
}

async fn confirm_write(rel: &str) -> Result<bool> {
    let mut out = tokio::io::stdout();
    out.write_all(format!("Allow write_file to '{rel}'? [y/N]: ").as_bytes())
        .await?;
    out.flush().await?;
    let mut line = String::new();
    BufReader::new(tokio::io::stdin())
        .read_line(&mut line)
        .await?;
   let ans = line.trim().to_lowercase(); 
   Ok(ans == "y" || ans == "yes")
}
