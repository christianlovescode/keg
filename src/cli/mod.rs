use clap::{Arg, ArgMatches, Command};

#[derive(Debug, Clone)]
pub enum KegCommand {
    New { task: String, deep: bool },
    Checkpoint {
        project: Option<String>,
        limit: Option<usize>,
        full: bool,
        full_all: bool,
        project_all: bool,
        strict_branch: bool,
        trunk: Option<String>,
        cursor_db: Option<String>,
        require_file_overlap: bool,
        branch_window: bool,
        since: Option<String>,
        to: Option<String>,
        out: Option<String>,
        json: bool,
        context_file: Option<String>,
    },
    List,
    Regenerate,
    Export { id: String },
    LedgerTail {
        context_file: Option<String>,
        n: usize,
        pretty: bool,
    },
    LedgerVacuum {
        context_file: Option<String>,
        drop_invalid: bool,
    },
    HookInstall,
    HookRemove,
}

pub fn build_cli() -> Command {
    Command::new("keg")
        .version(env!("CARGO_PKG_VERSION"))
        .author("Keg Contributors")
        .about("Context on Tap - AI-powered codebase indexing and prompt generation")
        .subcommand_required(false)
        .arg_required_else_help(false)
        .subcommand(
            Command::new("new")
                .about("Create a new task with AI-generated prompt")
                .arg(
                    Arg::new("task")
                        .help("Task description (can be multiline)")
                        .required(true)
                        .action(clap::ArgAction::Set)
                        .value_name("TASK")
                )
                .arg(
                    Arg::new("deep")
                        .long("deep")
                        .help("Enable deep indexing for maximum thoroughness")
                        .action(clap::ArgAction::SetTrue)
                )
        )
        .subcommand(
            Command::new("checkpoint")
                .about("Update current task with recent changes")
                .arg(
                    Arg::new("project")
                        .long("project")
                        .help("Project root path (defaults to repo root/CWD)")
                        .action(clap::ArgAction::Set)
                        .value_name("PATH")
                )
                .arg(
                    Arg::new("limit")
                        .long("limit")
                        .help("Max conversations to return (default 5-10)")
                        .action(clap::ArgAction::Set)
                        .value_parser(clap::value_parser!(usize))
                        .value_name("N")
                )
                .arg(
                    Arg::new("full")
                        .long("full")
                        .help("Expand full messages for top 1–2 conversations")
                        .action(clap::ArgAction::SetTrue)
                )
                .arg(
                    Arg::new("full-all")
                        .long("full-all")
                        .help("Expand full messages for all returned conversations (may be large)")
                        .action(clap::ArgAction::SetTrue)
                )
                .arg(
                    Arg::new("strict-branch")
                        .long("strict-branch")
                        .help("Only include conversations matching branch filters; otherwise fallback to recent")
                        .action(clap::ArgAction::SetTrue)
                )
                .arg(
                    Arg::new("require-file-overlap")
                        .long("require-file-overlap")
                        .help("Only include conversations that overlap branch files (ignore branch-token matches)")
                        .action(clap::ArgAction::SetTrue)
                )
                .arg(
                    Arg::new("branch-window")
                        .long("branch-window")
                        .help("If no strong matches, include conversations updated since merge-base..HEAD")
                        .action(clap::ArgAction::SetTrue)
                )
                .arg(
                    Arg::new("project-all")
                        .long("project-all")
                        .help("Return all conversations in this project (ignore branch filters)")
                        .action(clap::ArgAction::SetTrue)
                )
                .arg(
                    Arg::new("since")
                        .long("since")
                        .help("Start ref/commit/date for range (defaults to merge-base)")
                        .action(clap::ArgAction::Set)
                        .value_name("REF|DATE")
                )
                .arg(
                    Arg::new("trunk")
                        .long("trunk")
                        .help("Trunk/base branch to diff against (e.g., origin/main)")
                        .action(clap::ArgAction::Set)
                        .value_name("REF")
                )
                .arg(
                    Arg::new("to")
                        .long("to")
                        .help("End ref (defaults to HEAD)")
                        .action(clap::ArgAction::Set)
                        .value_name("REF")
                )
                .arg(
                    Arg::new("cursor-db")
                        .long("cursor-db")
                        .help("Path to a specific Cursor state.vscdb to read")
                        .action(clap::ArgAction::Set)
                        .value_name("PATH")
                )
                .arg(
                    Arg::new("out")
                        .long("out")
                        .help("Write synthesizer input JSON to file")
                        .action(clap::ArgAction::Set)
                        .value_name("FILE")
                )
                .arg(
                    Arg::new("json")
                        .long("json")
                        .help("Print the synthesizer input JSON (debug)")
                        .action(clap::ArgAction::SetTrue)
                )
                .arg(
                    Arg::new("context-file")
                        .long("context-file")
                        .help("Path to context file (default: .keg/context.txt)")
                        .action(clap::ArgAction::Set)
                        .value_name("PATH")
                )
                .arg(
                    Arg::new("full")
                        .long("full")
                        .help("Include more items from ledger (lift conservative caps)")
                        .action(clap::ArgAction::SetTrue)
                        .conflicts_with("full-all")
                )
        )
        .subcommand(
            Command::new("list")
                .about("List and select tasks for current repository")
        )
        .subcommand(
            Command::new("regenerate")
                .about("Regenerate prompt for current task with updated context")
        )
        .subcommand(
            Command::new("export")
                .about("Export task as JSON")
                .arg(
                    Arg::new("id")
                        .help("Task ID to export")
                        .required(true)
                        .action(clap::ArgAction::Set)
                        .value_name("ID")
                )
        )
        .subcommand(
            Command::new("ledger")
                .about("Manage the handoff ledger")
                .subcommand_required(true)
                .subcommand(
                    Command::new("tail")
                        .about("Show recent ledger entries")
                        .arg(
                            Arg::new("context-file")
                                .long("context-file")
                                .help("Path to context file (default: .keg/context.txt)")
                                .action(clap::ArgAction::Set)
                                .value_name("PATH")
                        )
                        .arg(
                            Arg::new("n")
                                .short('n')
                                .long("lines")
                                .help("Number of entries to show")
                                .action(clap::ArgAction::Set)
                                .value_parser(clap::value_parser!(usize))
                                .default_value("10")
                                .value_name("N")
                        )
                        .arg(
                            Arg::new("pretty")
                                .long("pretty")
                                .help("Pretty-print the entries")
                                .action(clap::ArgAction::SetTrue)
                        )
                )
                .subcommand(
                    Command::new("vacuum")
                        .about("Remove duplicate entries from ledger")
                        .arg(
                            Arg::new("context-file")
                                .long("context-file")
                                .help("Path to context file (default: .keg/context.txt)")
                                .action(clap::ArgAction::Set)
                                .value_name("PATH")
                        )
                        .arg(
                            Arg::new("drop-invalid")
                                .long("drop-invalid")
                                .help("Drop invalid lines instead of preserving them")
                                .action(clap::ArgAction::SetTrue)
                        )
                )
        )
        .subcommand(
            Command::new("hook")
                .about("Manage git hooks for automatic ledger updates")
                .subcommand_required(true)
                .subcommand(
                    Command::new("install")
                        .about("Install post-commit hook")
                )
                .subcommand(
                    Command::new("remove")
                        .about("Remove post-commit hook")
                )
        )
}

pub fn parse_command(matches: ArgMatches) -> KegCommand {
    match matches.subcommand() {
        Some(("new", sub_matches)) => {
            let task = sub_matches.get_one::<String>("task").unwrap().clone();
            let deep = sub_matches.get_flag("deep");
            KegCommand::New { task, deep }
        }
        Some(("checkpoint", sub_matches)) => {
            let project = sub_matches.get_one::<String>("project").cloned();
            let limit = sub_matches.get_one::<usize>("limit").cloned();
            let full = sub_matches.get_flag("full");
            let full_all = sub_matches.get_flag("full-all");
            let strict_branch = sub_matches.get_flag("strict-branch");
            let project_all = sub_matches.get_flag("project-all");
            let trunk = sub_matches.get_one::<String>("trunk").cloned();
            let since = sub_matches.get_one::<String>("since").cloned();
            let to = sub_matches.get_one::<String>("to").cloned();
            let cursor_db = sub_matches.get_one::<String>("cursor-db").cloned();
            let require_file_overlap = sub_matches.get_flag("require-file-overlap");
            let branch_window = sub_matches.get_flag("branch-window");
            let out = sub_matches.get_one::<String>("out").cloned();
            let json = sub_matches.get_flag("json");
            let context_file = sub_matches.get_one::<String>("context-file").cloned();
            KegCommand::Checkpoint { project, limit, full, full_all, project_all, strict_branch, trunk, cursor_db, require_file_overlap, branch_window, since, to, out, json, context_file }
        }
        Some(("list", _)) => KegCommand::List,
        Some(("regenerate", _)) => KegCommand::Regenerate,
        Some(("export", sub_matches)) => {
            let id = sub_matches.get_one::<String>("id").unwrap().clone();
            KegCommand::Export { id }
        }
        Some(("ledger", sub_matches)) => {
            match sub_matches.subcommand() {
                Some(("tail", tail_matches)) => {
                    let context_file = tail_matches.get_one::<String>("context-file").cloned();
                    let n = tail_matches.get_one::<usize>("n").cloned().unwrap_or(10);
                    let pretty = tail_matches.get_flag("pretty");
                    KegCommand::LedgerTail { context_file, n, pretty }
                }
                Some(("vacuum", vacuum_matches)) => {
                    let context_file = vacuum_matches.get_one::<String>("context-file").cloned();
                    let drop_invalid = vacuum_matches.get_flag("drop-invalid");
                    KegCommand::LedgerVacuum { context_file, drop_invalid }
                }
                _ => unreachable!("Unknown ledger subcommand"),
            }
        }
        Some(("hook", sub_matches)) => {
            match sub_matches.subcommand() {
                Some(("install", _)) => KegCommand::HookInstall,
                Some(("remove", _)) => KegCommand::HookRemove,
                _ => unreachable!("Unknown hook subcommand"),
            }
        }
        None => KegCommand::List, // Default to opening the TUI when no subcommand
        _ => unreachable!("Unknown subcommand"),
    }
}
