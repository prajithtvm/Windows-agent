use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Stdio;
use tokio::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaywrightResult {
    pub title: String,
    pub url: String,
    pub text_excerpt: String,
}

fn find_runner_script() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from("scripts/playwright-runner.mjs"),
        PathBuf::from("../scripts/playwright-runner.mjs"),
    ];
    candidates.into_iter().find(|p| p.exists())
}

pub async fn run_browser_task(
    url: &str,
    search_query: Option<&str>,
) -> Result<PlaywrightResult, String> {
    let script = find_runner_script()
        .ok_or_else(|| "Playwright runner script not found".to_string())?;

    let mut cmd = Command::new("node");
    cmd.arg(&script)
        .arg("--url")
        .arg(url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if let Some(q) = search_query {
        cmd.arg("--query").arg(q);
    }

    let output = cmd
        .output()
        .await
        .map_err(|e| format!("Failed to run Playwright Node bridge: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Playwright bridge unavailable or failed: {stderr}"));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str::<PlaywrightResult>(stdout.trim())
        .map_err(|e| format!("Invalid Playwright JSON output: {e}"))
}

