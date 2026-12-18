use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use clap::Parser;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json, to_value};
use tokio::time::sleep;
mod skills;
mod tools;

const MODEL: &str = "openrouter/free";
const BASE_URL: &str = "https://openrouter.ai/api/v1/chat/completions";
const MAX_STEPS: usize = 10;

#[derive(Parser)]
pub struct Args {
    pub prompt: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    let started = Instant::now();
    println!("Starting!");

    let args = Args::parse();
    let client = Client::builder()
        .timeout(Duration::from_secs(120))
        .build()?;

    let skills = skills::load_skills(std::path::Path::new("skills")).await?;
    println!("Loaded {} skill(s)", skills.len());

    let skill_prompt = skills::prompt_with_skills(&skills);

    let mut messages = vec![
        json!({ "role": "system", "content": skill_prompt }),
        json!({ "role": "user", "content": &args.prompt }),
    ];

    // let messages = vec![json!({ "role": "user", "content": &args.prompt })];

    let api_key = tokio::fs::read_to_string(".env")
        .await?
        .lines()
        .find_map(|l| l.trim().strip_prefix("OPENROUTER_KEY="))
        .context("API key  is missing in .env")?
        .trim()
        .trim_matches('"')
        .to_string();

    let tools = tools::build_tool_schemas();

    for step in 1..=MAX_STEPS {
        let step_duration = Instant::now();
        println!("[step {step}] calling model...");

        let resp = chat_to_llm(client.clone(), BASE_URL, &api_key, &messages, &tools).await?;
        let Some(msg) = resp.choices.first().map(|c| &c.message) else {
            anyhow::bail!("OpenRouter returned empty choices");
        };
        let Some(calls) = msg.tool_calls.as_deref().filter(|c| !c.is_empty()) else {
            println!(
                "[step {step}] finished in {:.1}s",
                step_duration.elapsed().as_secs_f64()
            );
            println!("{}", msg.content.as_deref().unwrap_or_default());
            println!("Finished task in {:.1}s", started.elapsed().as_secs_f64());
            return Ok(());
        };
        messages.push(to_value(msg)?);
        for tc in calls {
            println!("[step {step}] {}", tc.function.name);
            let out =
                tools::execute_tool(&tc.function.name, &tc.function.arguments, &skills, false)
                    .await
                    .unwrap_or_else(|e| format!("Error: {e}"));
            messages.push(json!({ "role": "tool", "tool_call_id": tc.id, "content": out }));
        }
        println!(
            "[step {step}] finished in {:.1}s",
            step_duration.elapsed().as_secs_f64()
        );
    }
    println!(
        "Stopped: max steps ({MAX_STEPS}) in {:.1}s",
        started.elapsed().as_secs_f64()
    );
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
                if attempt +1 < MAX_ATTEMPTS {
                    sleep(Duration::from_secs(1 + attempt as u64)).await;
                    continue;
                }
                return Err(anyhow::anyhow!("Request to llm failed : {}",e));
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
