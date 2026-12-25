use std::{ sync::Mutex};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tokio::{fs::{OpenOptions, read_to_string}, io::{AsyncWriteExt, BufWriter}, spawn, sync::mpsc::{self, Receiver, Sender}, task::JoinHandle};

static LOG_TX:Mutex<Option<Sender<String>>> = Mutex::new(None);

pub fn init() -> JoinHandle<()> {

    let (log_sender, log_receiver) = mpsc::channel::<String>(100);

    *LOG_TX.lock().unwrap() = Some(log_sender);
    spawn(async move {
        if let Err(e) = log_to_file(log_receiver).await {
            eprintln!("Logger failed : {e}");
        }
    })
}

pub fn log(msg:String) {
    if let Some(tx) = LOG_TX.lock().unwrap().as_ref() {
        let _ = tx.try_send(msg);
    }
}

pub async fn shutdown(handle: JoinHandle<()>) {
    *LOG_TX.lock().unwrap() = None;
    let _ = handle.await;
}

async fn log_to_file(mut receiver: Receiver<String>) -> Result<()> {
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open("./harness.log")
        .await?;

    let mut writer = BufWriter::new(file);

    while let Some(log) = receiver.recv().await {

        let mut lines = log.lines();
        let shown: Vec<&str> = lines.by_ref().take(5).collect();
        let remaining = lines.count();

        if remaining > 0 {
            println!("{}\n... (truncated, {remaining} more lines)", shown.join("\n"));
        } else {
            println!("{log}");
        }

        writer.write_all(log.as_bytes()).await?;
        writer.write_all(b"\n").await?;
        writer.flush().await?;
    }

    Ok(())
}


#[macro_export]
macro_rules! hlog {
    ($($arg:tt)*) => {
        $crate::logger::log(format!($($arg)*))
    };
}

#[derive(Serialize, Deserialize)]
struct ContextEntry {
    prompt: String,
    tools: Vec<String>,
    result: String,
}

pub async fn load_context(path: &str) -> String {
    let Ok(raw) = read_to_string(path).await else {
        return String::new();
    };

    let entries: Vec<ContextEntry> = raw
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();

    if entries.is_empty() {
        return String::new();
    }

    let mut out = String::from("\nRecent context (from context.jsonl):\n");
    for entry in entries {
        let tools_str = if entry.tools.is_empty() {
            "none".to_string()
        } else {
            entry.tools.join(", ")
        };
        out.push_str(&format!(
            "- Prompt: {}\n  Tools: {}\n  Result: {}\n",
            entry.prompt, tools_str, entry.result
        ));
    }
    out
}

pub async fn append_context(path: &str, prompt: &str, tools: &[String], res: &str) -> Result<()> {
    let mut file = OpenOptions::new().create(true).append(true).open(path).await?;

    let entry = ContextEntry {
        prompt: prompt.to_string(),
        tools: tools.to_vec(),
        result: res.chars().take(800).collect(),
    };

    let mut line = serde_json::to_string(&entry)?;
    line.push('\n');

    file.write_all(line.as_bytes()).await?;
    file.flush().await?;

    Ok(())
}