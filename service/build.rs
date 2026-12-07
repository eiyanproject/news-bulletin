// Embeds the git commit for news_bulletin_build_info. CI/packaging can set
// NEWS_BULLETIN_COMMIT instead; otherwise it is "unknown".
fn main() {
    let commit = std::env::var("NEWS_BULLETIN_COMMIT")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| {
            std::process::Command::new("git")
                .args(["rev-parse", "--short=12", "HEAD"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .map(|s| s.trim().to_string())
        })
        .unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=NEWS_BULLETIN_BUILD_COMMIT={commit}");
    println!("cargo:rerun-if-env-changed=NEWS_BULLETIN_COMMIT");
    println!("cargo:rerun-if-changed=../.git/HEAD");
}
