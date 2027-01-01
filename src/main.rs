mod adapter;
mod agent;
mod artifact;
mod context;
mod contract;
mod execution;
mod fabric;
mod model;
mod pi_events;
mod profile;
mod run;
mod source;
mod workspace;
use anyhow::Result;
use clap::{CommandFactory, Parser, Subcommand};
use serde_json::{Value, json};
use std::{path::PathBuf, process::ExitCode};

#[derive(Parser)]
#[command(version, about="Sinter — model-native development runtime", color=clap::ColorChoice::Never)]
struct Cli {
    /// Exact existing workspace root (otherwise search ancestors).
    #[arg(long, global = true)]
    root: Option<PathBuf>,
    /// Emit structured results and errors.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Action>,
}
#[derive(Subcommand)]
enum Action {
    /// Build a real spacer from measurements, without a model.
    Plate {
        requirements: String,
    },
    /// Translate a bounded Pi JSONL capture from stdin (no actions).
    PiEvents,
    /// Start a native conversation.
    Chat(agent::Options),
    /// Ask about this workspace with read-only tools.
    Ask {
        prompt: String,
        #[command(flatten)]
        opts: agent::Options,
    },
    /// Implement an objective with --cargo, --plate or an approved contract.
    Task {
        prompt: String,
        #[command(flatten)]
        opts: agent::Options,
    },
    /// Run a scripted native loop on a new disposable project.
    Demo {
        kind: model::Demo,
    },
    /// Continue a session (latest by default).
    Resume {
        id: Option<String>,
        #[command(flatten)]
        opts: agent::Options,
    },
    /// Inspect saved native conversations.
    Sessions {
        #[command(subcommand)]
        action: agent::Sessions,
    },
    /// Manage provider selection; only probe contacts an endpoint.
    Models {
        #[command(subcommand)]
        action: profile::Models,
    },
    /// Discover versioned operations and their argument schemas.
    Tools {
        #[command(subcommand)]
        action: fabric::Tools,
    },
    /// Add missing v1 files without replacing user content.
    Init,
    /// Inspect the workspace without repairing it.
    Status,
    /// Inspect available local capabilities.
    Doctor,
    /// Validate and display exact command and approval inputs.
    Contract {
        #[command(subcommand)]
        action: ContractAction,
    },
    /// Isolate a clean Git base, verify, review and integrate.
    Run {
        #[command(subcommand)]
        action: run::Action,
    },
    /// Check a bounded local snapshot without Git integration.
    Verify {
        #[arg(long)]
        contract: String,
        #[arg(long)]
        approve: String,
    },
    /// Inspect independent verification outcomes.
    Evidence {
        #[command(subcommand)]
        action: EvidenceAction,
    },
    /// Inspect portable knowledge, export selections and review proposals.
    Context {
        #[command(subcommand)]
        action: context::Action,
    },
    /// Create and list portable objectives.
    Objective {
        #[command(subcommand)]
        action: context::Objective,
    },
    Version,
}

#[derive(Subcommand)]
enum EvidenceAction {
    Show { id: String },
}
#[derive(Subcommand)]
enum ContractAction {
    Show { id: String },
    Validate { id: String },
}
#[derive(Debug, Clone, Copy)]
#[repr(u8)]
enum Exit {
    Missing = 3,
    Invalid = 4,
    Failed = 5,
    Unsupported = 6,
    Internal = 7,
}
impl std::fmt::Display for Exit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

fn app(cli: Cli) -> Result<(Value, u8)> {
    use std::io::IsTerminal;
    let Some(command) = cli.command.or_else(|| {
        (std::io::stdin().is_terminal() && !cli.json).then(|| Action::Chat(Default::default()))
    }) else {
        return Ok((Value::String(Cli::command().render_help().to_string()), 0));
    };
    match command {
        Action::PiEvents => return Ok((pi_events::stdin()?, 0)),
        Action::Models { action } => return Ok((profile::dispatch(action, cli.json)?, 0)),
        Action::Tools { action } => {
            return Ok((
                fabric::Broker::inspect(&std::env::current_dir()?).tools(action)?,
                0,
            ));
        }
        Action::Chat(opts) => {
            return agent::start(
                cli.root,
                agent::Input {
                    prompt: None,
                    resume: None,
                    demo: None,
                    opts,
                },
                cli.json,
            );
        }
        Action::Demo { kind } => return agent::demo(kind, cli.json),
        Action::Task { prompt, opts } => {
            anyhow::ensure!(
                opts.cargo || opts.contract.is_some() || opts.plate.is_some(),
                "choose --cargo, --plate or --contract and --approve"
            );
            return agent::start(
                cli.root,
                agent::Input {
                    prompt: Some(prompt),
                    resume: None,
                    demo: None,
                    opts,
                },
                cli.json,
            );
        }
        Action::Ask { prompt, opts } => {
            anyhow::ensure!(
                !opts.cargo && opts.contract.is_none() && opts.plate.is_none(),
                "ask is read-only"
            );
            return agent::start(
                cli.root,
                agent::Input {
                    prompt: Some(prompt),
                    resume: None,
                    demo: None,
                    opts,
                },
                cli.json,
            );
        }
        Action::Resume { id, opts } => {
            return agent::start(
                cli.root,
                agent::Input {
                    prompt: None,
                    resume: Some(id.unwrap_or_default()),
                    demo: None,
                    opts,
                },
                cli.json,
            );
        }
        Action::Version => return Ok((json!({"sinter":env!("CARGO_PKG_VERSION")}), 0)),
        Action::Doctor => return Ok((workspace::doctor(), 0)),
        _ => {}
    }
    let root = workspace::root(cli.root, matches!(command, Action::Init))?;
    let created = if matches!(command, Action::Init) {
        workspace::init(&root)?
    } else {
        vec![]
    };
    let mut issues = workspace::inspect(&root)?;
    if matches!(command, Action::Init | Action::Status) {
        let runs = match workspace::runs(&root) {
            Ok(v) => Some(v),
            Err(e) => {
                issues.push(format!("runtime runs: {e}"));
                None
            }
        };
        let code = if issues.is_empty() {
            0
        } else {
            Exit::Invalid as u8
        };
        return Ok((
            json!({"root":root,"supported_schema":1,"schema_version":issues.is_empty().then_some(1),"issues":issues,"created":created,"runs":runs,"capabilities":workspace::capabilities()}),
            code,
        ));
    }
    anyhow::ensure!(
        issues.is_empty(),
        "workspace incomplete: {issues:?}; inspect status or use init"
    );
    match command {
        Action::Contract {
            action: ContractAction::Show { id } | ContractAction::Validate { id },
        } => {
            let (c, raw, obj) = contract::Contract::load(&root, &id)?;
            Ok((
                json!({"contract":c,"objective":obj,"approve":contract::approval(&raw,&obj),"backend":execution::BACKEND}),
                0,
            ))
        }
        Action::Plate { requirements } => agent::plate(&root, &requirements),
        Action::Sessions { action } => Ok((agent::sessions(&root, action)?, 0)),
        Action::Run { action } => run::dispatch(&root, action),
        Action::Verify { contract, approve } => run::local(&root, &contract, &approve),
        Action::Evidence {
            action: EvidenceAction::Show { id },
        } => Ok((run::evidence(&root, &id)?, 0)),
        Action::Context { action } => context::dispatch(&root, action),
        Action::Objective { action } => Ok((context::objective(&root, action)?, 0)),
        _ => unreachable!(),
    }
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            if e.use_stderr() && std::env::args_os().any(|a| a == "--json") {
                eprintln!("{}", json!({"error":e.to_string(),"code":2}));
                return ExitCode::from(2);
            }
            e.exit()
        }
    };
    let machine = cli.json;
    match app(cli) {
        Ok((data, code)) => {
            if data.is_null() {
                return ExitCode::from(code);
            }
            if machine {
                println!("{data}")
            } else if let Some(patch) = data["patch"].as_str() {
                for line in patch.lines() {
                    println!(
                        "{}",
                        line.chars()
                            .map(|c| if c.is_control() && c != '\t' {
                                '�'
                            } else {
                                c
                            })
                            .collect::<String>()
                    )
                }
                println!(
                    "Changed: {}\nReview token: {}",
                    data["changed"], data["review_token"]
                );
            } else if let Some(s) = data.as_str() {
                println!("{s}")
            } else {
                println!("{data:#}")
            }
            ExitCode::from(code)
        }
        Err(e) => {
            let code = e.downcast_ref::<Exit>().copied().unwrap_or_else(|| {
                if e.is::<std::io::Error>() {
                    Exit::Internal
                } else {
                    Exit::Invalid
                }
            }) as u8;
            let message = format!("{e:#}");
            if machine {
                eprintln!("{}", json!({"code":code,"error":message}))
            } else {
                eprintln!("sinter: {}", message.escape_debug())
            }
            ExitCode::from(code)
        }
    }
}
