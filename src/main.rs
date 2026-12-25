use std::{
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use clap::Parser;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json, to_value};
use tokio::{
    fs::read_to_string, time::sleep,
};

use crate::logger::{append_context, load_context, shutdown};
mod skills;
mod tools;
mod logger;

const MODEL: &str = "openrouter/free";
const BASE_URL: &str = "https://openrouter.ai/api/v1/chat/completions";
const MAX_STEPS: usize = 100;

#[derive(Parser)]
pub struct Args {
    pub prompt: String,

    #[arg(long)]
    pub permissions : bool,

    #[arg(long,default_value = ".")]
    pub workspace : String,

}

#[tokio::main]

async fn main() -> Result<()> {
    let started = Instant::now();
    let log_handle = logger::init();

    let args = Args::parse();
    let workspace = tokio::fs::canonicalize(&args.workspace)
        .await
        .with_context(|| format!("Invalid workspace: {}", args.workspace))?;
    if !workspace.is_dir() {
        return Err(anyhow::anyhow!(
            "Workspace is not a directory: {}",
            workspace.display()
        ));
    }
    let client = Client::builder()
        .timeout(Duration::from_secs(120))
        .build()?;

    let skills = skills::load_skills(std::path::Path::new("skills")).await?;
    hlog!("Loaded {} skill(s)", skills.len());

    let mut skill_prompt = skills::prompt_with_skills(&skills);
    skill_prompt.push_str(&load_context("context.jsonl").await);

    let mut messages = vec![
        json!({ "role": "system", "content": skill_prompt }),
        json!({ "role": "user", "content": &args.prompt }),
    ];

    // let messages = vec![json!({ "role": "user", "content": &args.prompt })];

    let api_key = read_to_string(".env")
        .await?
        .lines()
        .find_map(|l| l.trim().strip_prefix("OPENROUTER_KEY="))
        .context("API key  is missing in .env")?
        .trim()
        .trim_matches('"')
        .to_string();

    let tools = tools::build_tool_schemas();

     let mut used_tools = Vec::new();

    for step in 1..=MAX_STEPS {
        let step_duration = Instant::now();
        hlog!("[step {step}] calling model...");

        let resp = chat_to_llm(client.clone(), BASE_URL, &api_key, &messages, &tools).await?;

        let Some(msg) = resp.choices.first().map(|c| &c.message) else {
            anyhow::bail!("OpenRouter returned empty choices");
        };
        let Some(calls) = msg.tool_calls.as_deref().filter(|c| !c.is_empty()) else {


            let answer = msg.content.as_deref().unwrap_or_default();
            if let Err(e) = append_context("context.jsonl", &args.prompt, &used_tools, answer).await
            {
                hlog!("Failed to save context.jsonl: {e}");
            }

            hlog!(
                "[step {step}] finished in {:.1}s",
                step_duration.elapsed().as_secs_f64()
            );
            hlog!("{}", msg.content.as_deref().unwrap_or_default());
            hlog!("Finished task in {:.1}s", started.elapsed().as_secs_f64());
            shutdown(log_handle).await;
            return Ok(());
        };
        messages.push(to_value(msg)?);
        for tc in calls {
            hlog!("[step {step}] {}", tc.function.name);

            let short_args: String = tc.function.arguments.chars().take(80).collect();
            used_tools.push(format!("{}({short_args})", tc.function.name));

            let out =
                tools::execute_tool(&tc.function.name, &tc.function.arguments, &skills, args.permissions, &workspace)
                    .await
                    .unwrap_or_else(|e| format!("Error: {e}"));

            hlog!("Output of tool call : {:?}",out);
            messages.push(json!({ "role": "tool", "tool_call_id": tc.id, "content": out }));
        }
        hlog!(
            "[step {step}] finished in {:.1}s",
            step_duration.elapsed().as_secs_f64()
        );
    }
    hlog!(
        "Stopped: max steps ({MAX_STEPS}) in {:.1}s",
        started.elapsed().as_secs_f64()
    );
    shutdown(log_handle).await;
    Ok(())
}

async fn chat_to_llm(
    client: Client,
    base_url: &str,
    api_key: &str,
    prompts: &[Value],
    tools: &Value,
) -> Result<ChatResp> {
    const MAX_ATTEMPTS: usize = 3;

    let req_body = json!({
        "model": MODEL,
        "messages": prompts,
        "tools" : tools
    });

    for attempt in 0..MAX_ATTEMPTS {
        let res = client
            .post(base_url)
            .bearer_auth(api_key)
            .json(&req_body)
            .send()
            .await;

        match res {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    match resp.json::<ChatResp>().await {
                        Ok(parsed) => return Ok(parsed),
                        // in case of receiving partial response or connection error
                        Err(_) if attempt + 1 < MAX_ATTEMPTS => {
                            sleep(Duration::from_secs(1 << attempt)).await;
                            continue;
                        }
                        Err(e) => return Err(anyhow::anyhow!("Invalid json from llm: {}", e)),
                    }
                }
                // attempt += 1;
                let err_body = resp.text().await.unwrap_or_default();
                let retryable =
                    status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
                if retryable && attempt + 1 < MAX_ATTEMPTS {
                    sleep(Duration::from_secs(1 << attempt)).await;
                    continue;
                }
                return Err(anyhow::anyhow!("LLM HTTP {}: {}", status, err_body));
            }
            Err(e) => {
                if attempt + 1 < MAX_ATTEMPTS {
                    sleep(Duration::from_secs(1 + attempt as u64)).await;
                    continue;
                }
                return Err(anyhow::anyhow!("Request to llm failed : {}", e));
            }
        }
    }

    Err(anyhow::anyhow!(
        "LLM request failed after {} attempts",
        MAX_ATTEMPTS
    ))
}



#[derive(Deserialize)]
struct ChatResp {
    choices: Vec<Choice>,
}
#[derive(Deserialize)]
struct Choice {
    message: LlmMessage,
}
#[derive(Deserialize, Serialize)]
struct LlmMessage {
    role: String,
    #[serde(default)]
    content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool_calls: Option<Vec<ToolCall>>,
}
#[derive(Deserialize, Serialize)]
struct ToolCall {
    id: String,
    #[serde(rename = "type")]
    kind: Option<String>,
    function: FnCall,
}
#[derive(Deserialize, Serialize)]
struct FnCall {
    name: String,
    arguments: String,
}
