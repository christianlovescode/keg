use clap::Command;

#[derive(Debug, Clone)]
pub enum KegCommand {
    Init,
    View,
    Tap,
    Setup(Option<String>),
}

pub fn build_cli() -> Command {
    Command::new("keg")
        .version("2.0.0")
        .author("KEG Contributors")
        .about("Context on Tap - Branch-centric context management for AI pair programming")
        .subcommand_required(false)
        .arg_required_else_help(false)
        .subcommand(
            Command::new("init")
                .about("Initialize KEG for current branch")
                .long_about(
                    "Creates .keg/<branch>-context.txt and updates Cursor rules\n\
                    to automatically log to the branch-specific context file"
                )
        )
        .subcommand(
            Command::new("view")
                .about("View the current context")
                .alias("show")
        )
        .subcommand(
            Command::new("tap")
                .about("Copy context to clipboard")
                .alias("copy")
        )
        .subcommand(
            Command::new("setup")
                .about("Setup AI tool integrations")
                .long_about(
                    "Configure KEG to work with AI assistants like Cursor, Claude Code, and Codex CLI.\n\
                    Run without arguments to detect and setup all available tools."
                )
                .arg(
                    clap::Arg::new("tool")
                        .help("Specific tool to setup (cursor, claude, codex, or all)")
                        .required(false)
                        .index(1)
                )
        )
}

pub fn parse_command(matches: clap::ArgMatches) -> Option<KegCommand> {
    match matches.subcommand() {
        Some(("init", _)) => Some(KegCommand::Init),
        Some(("view", _)) => Some(KegCommand::View),
        Some(("tap", _)) => Some(KegCommand::Tap),
        Some(("setup", sub_matches)) => {
            let tool = sub_matches.get_one::<String>("tool").cloned();
            Some(KegCommand::Setup(tool))
        },
        _ => None,
    }
}