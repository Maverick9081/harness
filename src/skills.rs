use std::{collections::BTreeMap, path::Path};

use anyhow::{Context, Result};
use tokio::fs::{read_dir, read_to_string};

#[derive(Debug, Clone)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub body: String,
}

pub async fn load_skills(dir: &Path) -> Result<BTreeMap<String, Skill>> {
    let mut skills: BTreeMap<String, Skill> = BTreeMap::new();
    let mut entries = match read_dir(dir).await {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(skills),
        Err(e) => return Err(e).with_context(|| format!("Reading {}", dir.display())),
    };
    while let Some(entry) = entries.next_entry().await? {
        let ft = entry.file_type().await?;
        let path = if ft.is_dir() {
            // This is not needed now
            entry.path().join("SKILL.md")
        } else if ft.is_file() && entry.path().extension().and_then(|e| e.to_str()) == Some("md") {
            entry.path()
        } else {
            continue;
        };
        let raw = match read_to_string(&path).await {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e).with_context(|| format!("Reading {}", path.display())),
        };
        let skill = parse_skill(&raw).with_context(|| format!("Parsing {}", path.display()))?;
        skills.insert(skill.name.clone(), skill);
    }
    Ok(skills)
}

// parse skill from the md file
pub fn parse_skill(raw: &str) -> Result<Skill> {
    let rest = raw
        .trim_start()
        .strip_prefix("---")
        .ok_or_else(|| anyhow::anyhow!("Missing opening '---' in skill file"))?;

    let (front, body) = rest
        .split_once("\n---")
        .ok_or_else(|| anyhow::anyhow!("Missing closing '---' in skill file"))?;

    let mut name = String::new();
    let mut description = String::new();
    for line in front.lines() {
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let val = val.trim().trim_matches('"');
        match key.trim() {
            "name" => name = val.to_string(),
            "description" => description = val.to_string(),
            _ => {}
        }
    }
    if name.is_empty() || description.is_empty() {
        return Err(anyhow::anyhow!(
            "SKILL.md must define non-empty name and description"
        ));
    }
    Ok(Skill {
        name,
        description,
        body: body.trim().to_string(),
    })
}

pub fn prompt_with_skills(skills: &BTreeMap<String, Skill>) -> String {
    let today = chrono::Utc::now().format("%Y-%m-%d");
    let mut prompt = format!(
        "Today's date is {today}. Treat this as the current date when searching or dating outputs.\n\
         Use tools to inspect files and verify facts before answering.\n\
         ALWAYS call `load_skill` first when the request matches any skill below.\n\
         Available skills:\n"
    );
    if skills.is_empty() {
        prompt.push_str("- (none)\n");
    } else {
        for skill in skills.values() {
            prompt.push_str(&format!("- {}: {}\n", skill.name, skill.description));
        }
    }
    prompt
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_skill_frontmatter() {
        let raw = "---\nname: txt-summary\ndescription: Summarize .txt files.\n---\n\n# Steps\n1. Read file.\n";
        let skill = parse_skill(raw).unwrap();
        assert_eq!(skill.name, "txt-summary");
        assert_eq!(skill.description, "Summarize .txt files.");
        assert_eq!(skill.body, "# Steps\n1. Read file.");
    }
}
