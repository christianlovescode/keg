mod cli_v2;
mod keg_v2;
mod tui_v2;
mod config;
mod llm;

use anyhow::Result;
use cli_v2::{KegCommand, build_cli, parse_command};
use keg_v2::Keg;

#[tokio::main]
async fn main() -> Result<()> {
    let matches = build_cli().get_matches();

    // If no subcommand, show interactive menu
    if let Some(cmd) = parse_command(matches) {
        handle_command(cmd).await?;
    } else {
        run_interactive_menu().await?;
    }

    Ok(())
}

async fn handle_command(cmd: KegCommand) -> Result<()> {
    let keg = Keg::new()?;

    match cmd {
        KegCommand::Init => {
            let output = keg.init()?;
            println!("{}", output);
        }
        KegCommand::View => {
            let context = keg.view_context()?;
            println!("{}", context);
        }
        KegCommand::Tap => {
            println!("🤖 Generating AI-enhanced prompt...");
            let prompt = keg.tap_with_ai("", |status| {
                println!("  {}", status);
            }).await?;
            println!("\n{}", prompt);
            println!("\n✅ AI prompt generated!");
        }
        KegCommand::Setup(tool) => {
            let output = keg.setup_tools(tool.as_deref())?;
            println!("{}", output);
        }
    }

    Ok(())
}

async fn run_interactive_menu() -> Result<()> {
    tui_v2::run_menu().await
}