use serde::Deserialize;
use std::env;
use std::io::{self, Write};
use std::time::Duration;

const GITHUB_API: &str = "https://api.github.com";
const DOCKERHUB_API: &str = "https://hub.docker.com/v2/repositories";
const IMAGE: &str = "paritypr/polkadot-parachain-debug";
const POLL_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
struct PrResponse {
    number: u64,
    title: String,
    head: HeadRef,
}

#[derive(Deserialize)]
struct HeadRef {
    sha: String,
}

#[derive(Deserialize)]
struct TagsResponse {
    results: Vec<Tag>,
}

#[derive(Deserialize)]
struct Tag {
    name: String,
}

fn parse_pr_url(url: &str) -> Option<(&str, &str, u64)> {
    // https://github.com/{owner}/{repo}/pull/{number}
    let url = url.trim_end_matches('/');
    let parts: Vec<&str> = url.split('/').collect();
    let len = parts.len();
    if len < 4 || parts[len - 2] != "pull" {
        return None;
    }
    let number: u64 = parts[len - 1].parse().ok()?;
    let repo = parts[len - 3];
    let owner = parts[len - 4];
    Some((owner, repo, number))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pr_url = env::args().nth(1).unwrap_or_else(|| {
        "https://github.com/paritytech/polkadot-sdk/pull/11309".to_string()
    });

    let (owner, repo, pr_number) = parse_pr_url(&pr_url).expect("Invalid PR URL");
    println!("Tracking PR #{pr_number} in {owner}/{repo}\n");

    let client = reqwest::Client::builder()
        .user_agent("docker-pr/0.1")
        .build()?;

    // 1. Get latest commit hash from the PR
    let api_url = format!("{GITHUB_API}/repos/{owner}/{repo}/pulls/{pr_number}");
    let pr: PrResponse = client.get(&api_url).send().await?.json().await?;
    println!("PR Title: {}", pr.title);

    let full_sha = &pr.head.sha;
    let short_sha = &full_sha[..8];

    println!("Latest commit: {full_sha}");
    println!("Looking for Docker tag: {pr_number}-{short_sha}");

    let expected_tag = format!("{}-{}", pr.number, short_sha);

    // 2. Poll Docker Hub until the tag appears
    println!("Polling Docker Hub every {}s...", POLL_INTERVAL.as_secs());
    loop {
        match check_tag_exists(&client, &expected_tag).await {
            Ok(true) => {
                println!("\nFound! Image is available:");
                println!("  docker pull {IMAGE}:{expected_tag}");
                break;
            }
            Ok(false) => {
                print!(".");
                io::stdout().flush().ok();
            }
            Err(e) => {
                eprintln!("\nWarning: failed to query Docker Hub: {e}");
            }
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    Ok(())
}

async fn check_tag_exists(
    client: &reqwest::Client,
    expected_tag: &str,
) -> Result<bool, Box<dyn std::error::Error>> {
    // Fetch recent tags sorted by last_updated and check if our tag is among them.
    // New PR images appear near the top when freshly pushed.
    let url = format!(
        "{DOCKERHUB_API}/{IMAGE}/tags/?page_size=100&ordering=last_updated"
    );
    let resp: TagsResponse = client.get(&url).send().await?.json().await?;
    Ok(resp.results.iter().any(|t| t.name == expected_tag))
}
