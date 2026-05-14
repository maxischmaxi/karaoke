use anyhow::Context;
use clap::Parser;
use karaoke::cli::Cli;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "karaoke=info,warn".into()),
        )
        .with_target(false)
        .init();

    let cli = Cli::parse();
    karaoke::pipeline::run(cli)
        .await
        .context("karaoke generation failed")?;
    Ok(())
}
