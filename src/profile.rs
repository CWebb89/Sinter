//! User configuration only. Selection never reads a credential or opens a connection.
use crate::{model, workspace};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, env, os::unix::fs::MetadataExt, path::PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Chat,
    Responses,
    Messages,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Auth {
    None,
    Bearer,
    XApiKey,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Service {
    pub protocol: Protocol,
    pub endpoint: String,
    pub auth: Auth,
    pub key_env: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    service: String,
    model: String,
    #[serde(default)]
    text_only: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    default: String,
    services: BTreeMap<String, Service>,
    profiles: BTreeMap<String, Profile>,
}

#[derive(Clone)]
pub struct Client {
    pub name: String,
    pub service: String,
    pub target: Service,
    pub model: String,
    pub text_only: bool,
}

fn validate_model(model: &str) -> Result<()> {
    ensure!(
        (1..=128).contains(&model.len()) && model.bytes().all(|b| b.is_ascii_graphic()),
        "expected a nonempty model ID without spaces (max 128 bytes)"
    );
    Ok(())
}

impl Service {
    fn validate(&self) -> Result<()> {
        let endpoint = &self.endpoint;
        let uri: ureq::http::Uri = endpoint
            .parse()
            .map_err(|_| anyhow::anyhow!("invalid endpoint URL"))?;
        let authority = uri.authority().context("missing endpoint authority")?;
        let host = authority.host();
        let suffix = match self.protocol {
            Protocol::Chat => "/chat/completions",
            Protocol::Responses => "/responses",
            Protocol::Messages => "/messages",
        };
        let port = uri.port_u16();
        let expected = match port {
            Some(p) if p != 0 => format!("{host}:{p}"),
            _ => host.to_owned(),
        };
        ensure!(
            endpoint.len() <= 2048
                && !host.is_empty()
                && authority.as_str() == expected
                && !authority.as_str().contains(['@', '%', '\\'])
                && uri.query().is_none()
                && !endpoint.contains('#')
                && uri.path().ends_with(suffix)
                && !uri.path().contains(['%', '\\'])
                && !uri.path().split('/').any(|p| matches!(p, "." | "..")),
            "use a full endpoint ending in {suffix}, without credentials, query or fragment"
        );
        ensure!(
            uri.scheme_str() == Some("https")
                || (uri.scheme_str() == Some("http") && matches!(host, "127.0.0.1" | "[::1]")),
            "HTTPS required except numeric loopback"
        );
        Ok(())
    }
}

impl Config {
    fn load() -> Result<Self> {
        let home = PathBuf::from(
            env::var_os("HOME").context("set HOME or use SINTER_ENDPOINT and SINTER_MODEL")?,
        );
        let path = home.join(".config/sinter/providers.toml");
        ensure!(home.is_absolute(), "HOME must be absolute");
        let setup = "no user profiles: see sinter models example; save as ~/.config/sinter/providers.toml or try sinter demo read";
        ensure!(path.try_exists()?, "{setup}");
        ensure!(
            path.canonicalize()? == path,
            "use a physical config path, not symlinks"
        );
        for p in path.ancestors() {
            if p.starts_with(&home) {
                let m = p.symlink_metadata()?;
                ensure!(
                    m.uid() == unsafe { libc::geteuid() }
                        && m.mode() & 0o022 == 0
                        && (p != path || (m.is_file() && m.nlink() == 1)),
                    "user config and directories must be owner-controlled, not group/world writable or linked"
                );
            }
            if p != path {
                ensure!(
                    !p.join(".git").try_exists()? && !p.join(".sinter").try_exists()?,
                    "keep user profiles outside repositories and workspaces"
                );
            }
        }
        Self::parse(&workspace::read(&path, 64 << 10)?)
    }

    fn parse(bytes: &[u8]) -> Result<Self> {
        let c: Config = toml::from_slice(bytes).map_err(|e| {
            let line = e.span().map(|s| bytes[..s.start.min(bytes.len())].iter().filter(|b| **b==b'\n').count()+1);
            anyhow::anyhow!("invalid providers.toml near line {}; compare sinter models example (no literal keys or extra fields)",line.unwrap_or(1))
        })?;
        ensure!(
            c.profiles.contains_key(&c.default),
            "default must name an existing profile"
        );
        let mut bindings = BTreeMap::new();
        for (name, s) in &c.services {
            workspace::id(name).map_err(|_| anyhow::anyhow!("invalid service name"))?;
            s.validate()
                .with_context(|| format!("check service {name}"))?;
            match (s.auth, &s.key_env) {
                (Auth::None, None) => (),
                (Auth::None, Some(_)) => bail!("remove key_env for keyless service {name}"),
                (_, None) => bail!("missing key_env for service {name}"),
                (_, Some(key)) => {
                    ensure!(
                        key.len() <= 80
                            && key
                                .strip_prefix("SINTER_KEY_")
                                .is_some_and(|tail| !tail.is_empty()
                                    && tail.bytes().all(|b| b.is_ascii_uppercase()
                                        || b.is_ascii_digit()
                                        || b == b'_')),
                        "service {name}: key_env must name a dedicated SINTER_KEY_ variable (uppercase)"
                    );
                    ensure!(
                        bindings.insert(key, &s.endpoint).is_none(),
                        "use a separate credential reference for each service; share the service between models"
                    );
                    match key.as_str() {
                        "SINTER_KEY_OPENAI" => ensure!(
                            matches!(
                                s.endpoint.as_str(),
                                "https://api.openai.com/v1/responses"
                                    | "https://api.openai.com/v1/chat/completions"
                            ) && s.auth == Auth::Bearer,
                            "OpenAI credential requires the official OpenAI endpoint and bearer auth"
                        ),
                        "SINTER_KEY_ANTHROPIC" => ensure!(
                            s.endpoint == "https://api.anthropic.com/v1/messages"
                                && s.auth == Auth::XApiKey,
                            "Anthropic credential requires the official Messages endpoint and x-api-key"
                        ),
                        _ => (),
                    }
                }
            }
        }
        for (name, p) in &c.profiles {
            ensure!(
                workspace::id(name).is_ok() && name != "env",
                "invalid profile name (env is reserved)"
            );
            ensure!(
                c.services.contains_key(&p.service),
                "unknown service in profile {name}"
            );
            validate_model(&p.model).with_context(|| format!("check profile {name}"))?;
        }
        Ok(c)
    }

    fn select(&self, name: &str) -> Result<Client> {
        let p = self
            .profiles
            .get(name)
            .context("unknown profile; see sinter models list")?;
        Ok(Client {
            name: name.into(),
            service: p.service.clone(),
            target: self.services[&p.service].clone(),
            model: p.model.clone(),
            text_only: p.text_only,
        })
    }
}

impl Client {
    fn legacy() -> Result<Self> {
        let target = Service {
            endpoint: env::var("SINTER_ENDPOINT")
                .context("set SINTER_ENDPOINT to a full Chat Completions URL")?,
            protocol: Protocol::Chat,
            auth: Auth::Bearer,
            key_env: Some("SINTER_API_KEY".into()),
        };
        target.validate()?;
        Ok(Self {
            name: "env".into(),
            service: "env".into(),
            target,
            model: env::var("SINTER_MODEL")
                .context("set SINTER_MODEL to the service's model ID")?,
            text_only: env::var("SINTER_TEXT_ONLY").as_deref() == Ok("1"),
        })
    }

    pub fn select(name: Option<&str>, model: Option<&str>) -> Result<Self> {
        let legacy = env::var_os("SINTER_ENDPOINT").is_some();
        let mut c = if name == Some("env") || (name.is_none() && legacy) {
            Self::legacy()?
        } else {
            ensure!(
                !legacy,
                "unset SINTER_ENDPOINT before selecting a named profile; no endpoint overrides"
            );
            let config = Config::load()?;
            config.select(name.unwrap_or(&config.default))?
        };
        if let Some(id) = model {
            c.model = id.into();
        }
        validate_model(&c.model)?;
        Ok(c)
    }

    pub fn with_model(&self, id: &str) -> Result<Self> {
        validate_model(id)?;
        Ok(Self {
            model: id.into(),
            ..self.clone()
        })
    }

    pub fn info(&self) -> Value {
        json!({"configured":true,"profile":self.name,"service":self.service,"endpoint":self.target.endpoint,"model":self.model,"protocol":self.target.protocol,
            "auth":self.target.auth,"key_env":self.target.key_env,"credential_checked":false,"stream":"SSE","tools_requested":!self.text_only,
            "attachments":false,"live_checked":false,"transfer":"prompt, session history, workspace map, selected tool outputs and evidence summaries",
            "max_requests_per_turn":10,"max_output_tokens_per_request":2048,"cost":"unknown; enforce spend limit at endpoint"})
    }
}

pub fn info() -> Value {
    match Client::select(None, None) {
        Ok(c) => c.info(),
        Err(e) => {
            json!({"configured":false,"reason":format!("{e:#}"),"offline":"sinter demo read"})
        }
    }
}

#[derive(clap::Subcommand)]
pub enum Models {
    /// Print a starter providers.toml. Never writes configuration.
    Example,
    /// List local profiles without contacting providers or reading keys.
    List,
    /// Validate local configuration only. Does not check keys or connectivity.
    Check {
        profile: Option<String>,
        #[arg(long)]
        model: Option<String>,
    },
    /// One potentially billable synthetic text request; no workspace or history.
    Probe {
        profile: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        send_to: String,
    },
}

pub fn dispatch(action: Models, machine: bool) -> Result<Value> {
    match action {
        Models::Example => Ok(Value::String(include_str!("providers.toml").into())),
        Models::List => {
            let (default, profiles) = if env::var_os("SINTER_ENDPOINT").is_some() {
                ("env".to_owned(), vec![Client::select(Some("env"), None)?])
            } else {
                let config = Config::load()?;
                let profiles = config
                    .profiles
                    .keys()
                    .map(|n| config.select(n))
                    .collect::<Result<Vec<_>>>()?;
                (config.default, profiles)
            };
            if machine {
                let profiles: Vec<_> = profiles.iter().map(Client::info).collect();
                return Ok(json!({"default":default,"profiles":profiles}));
            }
            let mut rows = vec![format!("Default: {default} · offline configuration only")];
            for c in profiles {
                rows.push(format!(
                    "{} · {} · {} · {}",
                    c.name,
                    c.model,
                    if c.text_only { "text only" } else { "tools" },
                    c.target.endpoint
                ));
            }
            if default == "env" {
                rows.push("Unset SINTER_ENDPOINT to use named profiles.".into());
            } else {
                rows.push("Select with --profile NAME or /use NAME in chat.".into());
            }
            Ok(Value::String(rows.join("\n")))
        }
        Models::Check { profile, model } => {
            Ok(Client::select(profile.as_deref(), model.as_deref())?.info())
        }
        Models::Probe {
            profile,
            model,
            send_to,
        } => model::probe(
            Client::select(profile.as_deref(), model.as_deref())?.grant(Some(&send_to))?,
        ),
    }
}
