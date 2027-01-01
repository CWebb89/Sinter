use crate::{
    Exit,
    adapter::{Adapter, Kind},
    contract::{self, Contract, digest},
    execution::{self, Outcome, Record},
    source::{self, Files, Revision, identity},
    workspace::*,
};
use anyhow::{Context, Result, bail, ensure};
use clap::Subcommand;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;

#[derive(Subcommand)]
pub enum Action {
    /// Freeze objective, checks and clean Git source.
    Create {
        #[arg(long)]
        contract: String,
        #[arg(long)]
        objective: String,
        #[arg(long)]
        initial_index: bool,
    },
    /// Return a bounded packet. --save retains a new local checkpoint.
    Handoff {
        id: String,
        #[arg(long)]
        save: bool,
    },
    /// Offer a manual session or mediate one mock edit from stdin. Providers disabled.
    Execute {
        id: String,
        #[arg(long, value_enum)]
        adapter: Kind,
    },
    List,
    Show {
        id: String,
    },
    /// Verify staged source using the exact contract show token.
    Verify {
        id: String,
        #[arg(long)]
        approve: String,
    },
    Diff {
        id: String,
    },
    /// Explicitly accept the diff token or reject this run.
    Review {
        id: String,
        #[arg(long, required_unless_present = "reject", conflicts_with = "reject")]
        approve: Option<String>,
        #[arg(long)]
        reject: bool,
    },
    /// Preview integration unless --approve matches the reviewed token.
    Apply {
        id: String,
        #[arg(long)]
        approve: Option<String>,
    },
    /// Retain attempts and reopen an interrupted, failed or stale run.
    Resume {
        id: String,
    },
    Cancel {
        id: String,
    },
}

pub(crate) fn now() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}
fn atomic(path: &Path, value: &impl Serialize) -> Result<()> {
    atomic_bytes(path, &serde_json::to_vec_pretty(value)?)
}
pub(crate) fn atomic_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().context("missing state parent")?;
    let mut temp = NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.write_all(b"\n")?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    File::open(parent)?.sync_all()?;
    Ok(())
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum State {
    Ready,
    Verifying,
    Failed,
    Verified,
    Reviewed,
    Applying,
    Applied,
    Cancelled,
    Rejected,
}
use State::*;
impl State {
    fn permits(self, next: State) -> bool {
        matches!(
            (self, next),
            (Ready, Verifying | Cancelled)
                | (Verifying, Failed | Verified | Cancelled | Ready)
                | (Failed | Cancelled, Ready)
                | (Verified, Ready | Reviewed | Rejected | Cancelled)
                | (Reviewed, Ready | Applying | Rejected | Cancelled)
                | (Applying, Applied)
        )
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    sequence: usize,
    at_ms: u128,
    actor: String,
    kind: String,
    state: State,
    attempt: u32,
    data: Value,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: u32,
    id: String,
    root: PathBuf,
    tree: PathBuf,
    revision: Option<Revision>,
    #[serde(default)]
    native: bool,
    base: String,
    objective_sha256: String,
    contract_sha256: String,
    backend: String,
    attempt: u32,
    state: State,
    adapter: String,
    events: Vec<Event>,
    evidence_sha256: Option<String>,
    review: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    schema_version: u32,
    run: String,
    attempt: u32,
    at_ms: u128,
    source: String,
    patch: String,
    contract: String,
    objective: String,
    backend: String,
    environment: String,
    changed: Vec<String>,
    violations: Vec<String>,
    records: Vec<Record>,
    outcome: Outcome,
}

struct Run {
    dir: PathBuf,
    m: Manifest,
    c: Contract,
    objective: String,
    approval: String,
}
impl Run {
    fn start(
        root: &Path,
        name: &str,
        objective_id: Option<&str>,
        initial_index: bool,
    ) -> Result<Self> {
        let (c, raw, objective) = Contract::load(root, name)?;
        if let Some(oid) = objective_id {
            ensure!(c.objective_id == oid, "objective does not match contract")
        }
        Self::freeze(
            root,
            c,
            raw,
            objective,
            objective_id.is_some(),
            initial_index,
            false,
        )
    }
    fn freeze(
        root: &Path,
        c: Contract,
        raw: String,
        objective: String,
        git: bool,
        initial_index: bool,
        native: bool,
    ) -> Result<Self> {
        let runs = checked(root, RUNS)?;
        let tmp = tempfile::Builder::new()
            .prefix("r-")
            .rand_bytes(16)
            .tempdir_in(&runs)?;
        let dir = tmp.path().to_owned();
        let id = dir
            .file_name()
            .and_then(|s| s.to_str())
            .context("invalid run id")?
            .to_owned();
        // Stop ordinary Git discovery in manual sessions before it reaches primary.
        create(
            &dir.join(".git"),
            b"Sinter staging area: no Git operations here\n",
        )?;
        let tree = dir.join("tree");
        let base = dir.join("base");
        mkdir(&tree)?;
        mkdir(&base)?;
        mkdir(&dir.join("evidence"))?;
        create(&dir.join("objective.snapshot.md"), &objective)?;
        create(&dir.join("contract.snapshot.toml"), &raw)?;
        let (revision, files) = if git {
            let (rev, files) = source::clean(root, Some(&base), initial_index, native)?;
            (Some(rev), files)
        } else {
            (None, source::scan(root, Some(&base), true)?)
        };
        ensure!(
            source::scan(&base, Some(&tree), false)? == files,
            "base changed while copying"
        );
        let m = Manifest {
            schema_version: 1,
            id,
            root: root.into(),
            tree,
            revision,
            native,
            base: identity(&files)?,
            objective_sha256: digest(&objective),
            contract_sha256: digest(&raw),
            backend: execution::BACKEND.into(),
            attempt: 0,
            state: Ready,
            adapter: "manual".into(),
            events: vec![],
            evidence_sha256: None,
            review: None,
        };
        let approval = contract::approval(&raw, &objective);
        let mut r = Self {
            dir,
            m,
            c,
            objective,
            approval,
        };
        r.event("runtime","created",json!({"approval":r.approval,"policy":"read-only checks, no providers","max_attempts":16}))?;
        // Publish only complete runs; ordinary validation failures drop our scratch copy.
        let _published = tmp.keep();
        Ok(r)
    }
    fn load(root: &Path, name: &str) -> Result<Self> {
        id(name)?;
        let dir = checked(root, &format!("{RUNS}/{name}"))?;
        let m: Manifest = serde_json::from_slice(
            &read(&dir.join("manifest.json"), 4 << 20)
                .context("incomplete run; retain directory for inspection")?,
        )?;
        ensure!(
            m.schema_version == 1
                && m.id == name
                && m.root == root
                && m.tree == dir.join("tree")
                && m.backend == execution::BACKEND
                && m.attempt <= 16,
            "inconsistent manifest"
        );
        ensure!(
            m.events
                .last()
                .is_some_and(|e| e.state == m.state && e.attempt == m.attempt)
                && m.events.iter().enumerate().all(|(i, e)| i == e.sequence),
            "inconsistent events"
        );
        let raw = string(&dir.join("contract.snapshot.toml"))?;
        let objective = string(&dir.join("objective.snapshot.md"))?;
        ensure!(
            digest(&raw) == m.contract_sha256 && digest(&objective) == m.objective_sha256,
            "frozen inputs changed"
        );
        ensure!(
            m.events
                .first()
                .is_some_and(|e| e.kind == "created" && e.attempt == 0 && e.state == Ready)
                && m.events.windows(2).all(|pair| {
                    let (a, b) = (&pair[0], &pair[1]);
                    let increment = u32::from(a.state == Ready && b.state == Verifying);
                    (a.state == b.state || a.state.permits(b.state))
                        && a.attempt.checked_add(increment) == Some(b.attempt)
                }),
            "invalid event history"
        );
        let c = Contract::parse(&raw)?;
        let approval = contract::approval(&raw, &objective);
        Ok(Self {
            dir,
            m,
            c,
            objective,
            approval,
        })
    }
    fn event(&mut self, actor: &str, kind: &str, data: Value) -> Result<()> {
        self.m.events.push(Event {
            sequence: self.m.events.len(),
            at_ms: now(),
            actor: actor.into(),
            kind: kind.into(),
            state: self.m.state,
            attempt: self.m.attempt,
            data,
        });
        atomic(&self.dir.join("manifest.json"), &self.m)
    }
    fn change(&mut self, state: State, actor: &str, kind: &str, data: Value) -> Result<()> {
        ensure!(
            self.m.state.permits(state),
            "cannot transition {:?} to {state:?}",
            self.m.state
        );
        self.m.state = state;
        self.event(actor, kind, data)
    }
    fn marker(&self) -> PathBuf {
        self.dir.join(format!("cancel-{}", self.m.attempt))
    }
    fn summary(&self) -> Value {
        json!({"id":self.m.id,"state":self.m.state,"attempt":self.m.attempt,"tree":self.m.tree,"revision":self.m.revision,"approve":self.approval,"backend":self.m.backend,"review":self.m.review})
    }
    fn inputs(&self) -> Result<(Files, Files)> {
        let base = source::scan(&self.dir.join("base"), None, false)?;
        ensure!(identity(&base)? == self.m.base, "base snapshot drift");
        Ok((base, source::scan(&self.m.tree, None, false)?))
    }
    fn patch(&self) -> Result<Vec<u8>> {
        if self.m.revision.is_some() {
            source::patch(&self.m.root, &self.m.id)
        } else {
            Ok(vec![])
        }
    }
    fn evidence_path(&self, n: u32) -> Result<PathBuf> {
        checked(&self.dir, &format!("evidence/{n}.json"))
    }
    fn evidence(&self, n: u32) -> Result<Evidence> {
        let data = read(&self.evidence_path(n)?, 8 << 20)?;
        let hash = digest(&data);
        ensure!(
            self.m
                .events
                .iter()
                .any(|e| e.attempt == n && e.kind == "verification" && e.data["sha256"] == hash),
            "unbound or changed evidence"
        );
        let e: Evidence = serde_json::from_slice(&data)?;
        ensure!(
            e.run == self.m.id
                && e.attempt == n
                && e.schema_version == 1
                && e.contract == self.m.contract_sha256
                && e.objective == self.m.objective_sha256,
            "wrong evidence identity"
        );
        Ok(e)
    }
    fn verify(&mut self, token: &str) -> Result<(Value, u8)> {
        self.verify_native(token, false)
    }
    fn verify_native(&mut self, token: &str, diagnostics: bool) -> Result<(Value, u8)> {
        ensure!(
            self.m.state == Ready && self.m.attempt < 16,
            "not ready or attempt limit reached; inspect run show"
        );
        execution::authorize(&self.approval, token)?;
        execution::listen()?;
        let (base, tree) = self.inputs()?;
        let changed = source::changes(&base, &tree);
        let violations: Vec<_> = changed
            .iter()
            .filter(|s| !self.c.scope.allows(s))
            .cloned()
            .collect();
        let source = identity(&tree)?;
        let patch = digest(self.patch()?);
        self.m.attempt += 1;
        self.change(
            Verifying,
            "operator",
            "approved",
            json!({"approval":token,"source":source}),
        )?;
        let marker = self.marker();
        // Never run against the live editor tree, even if a file is changed and reverted.
        let snapshot = tempfile::Builder::new()
            .prefix("verify-")
            .tempdir_in(&self.dir)?;
        ensure!(
            source::scan(&self.m.tree, Some(snapshot.path()), false)? == tree,
            "source changed during freeze"
        );
        let mut records = vec![];
        if violations.is_empty() {
            for i in 0..self.c.checks.len() {
                self.event("runtime", "launch", json!({"check":self.c.checks[i].id}))?;
                let r = execution::check(snapshot.path(), &self.c.checks[i], &marker, diagnostics)?;
                self.event("runtime", "observed", json!(&r))?;
                records.push(r);
            }
        }
        let outcome = if execution::cancelled(&marker) {
            Outcome::Cancelled
        } else if !violations.is_empty()
            || source::scan(snapshot.path(), None, false)? != tree
            || self.inputs()?.1 != tree
            || digest(self.patch()?) != patch
        {
            Outcome::Invalidated
        } else if records
            .iter()
            .all(|r| !r.required || r.outcome == Outcome::Passed)
        {
            Outcome::Passed
        } else {
            Outcome::Failed
        };
        let e = Evidence {
            schema_version: 1,
            run: self.m.id.clone(),
            attempt: self.m.attempt,
            at_ms: now(),
            source,
            patch,
            contract: self.m.contract_sha256.clone(),
            objective: self.m.objective_sha256.clone(),
            backend: self.m.backend.clone(),
            environment: execution::environment(),
            changed,
            violations,
            records,
            outcome,
        };
        let data = serde_json::to_vec_pretty(&e)?;
        ensure!(
            data.len() <= 8 << 20,
            "evidence exceeds 8 MiB; narrow scope and resume"
        );
        create(&self.evidence_path(self.m.attempt)?, &data)?;
        self.m.evidence_sha256 = Some(digest(data));
        let state = match outcome {
            Outcome::Passed => Verified,
            Outcome::Cancelled => Cancelled,
            _ => Failed,
        };
        self.change(
            state,
            "runtime",
            "verification",
            json!({"sha256":self.m.evidence_sha256,"outcome":outcome}),
        )?;
        Ok((
            json!({"run":self.summary(),"evidence":e}),
            if state == Verified {
                0
            } else {
                Exit::Failed as u8
            },
        ))
    }
    fn current(&self, files: &Files, patch: &[u8]) -> Result<String> {
        ensure!(
            matches!(self.m.state, Verified | Reviewed),
            "verification required"
        );
        let e = self.evidence(self.m.attempt)?;
        ensure!(
            e.outcome == Outcome::Passed
                && e.source == identity(files)?
                && e.patch == digest(patch)
                && e.violations.is_empty(),
            "stale verification; resume and verify again"
        );
        ensure!(
            e.records.len() == self.c.checks.len()
                && e.records
                    .iter()
                    .zip(&self.c.checks)
                    .all(|(r, c)| r.id == c.id
                        && r.required == c.required
                        && (!c.required || r.outcome == Outcome::Passed && r.exit_code == Some(0))),
            "required evidence missing"
        );
        let hash = digest(read(&self.evidence_path(self.m.attempt)?, 8 << 20)?);
        ensure!(
            self.m.evidence_sha256.as_ref() == Some(&hash),
            "evidence mismatch"
        );
        Ok(hash)
    }
    fn handoff(&self) -> Result<Value> {
        let (base, tree) = self.inputs()?;
        let changed = source::changes(&base, &tree);
        let docs: Vec<_> = tree
            .keys()
            .filter(|p| p.starts_with(".sinter/") && p.ends_with(".md"))
            .collect();
        let last = self
            .m
            .events
            .iter()
            .rev()
            .filter(|e| {
                e.kind == "observed" || e.kind == "verification" || e.kind == "adapter_error"
            })
            .take(8)
            .collect::<Vec<_>>();
        let suggestion = match self.m.state {
            Ready => "Inspect frozen constraints, edit the staged tree and verify.",
            Verified => "Inspect run diff and independent checks before review.",
            Reviewed => "Preview run apply and recheck destination.",
            Applying => "Inspect destination manually; never retry blindly.",
            Applied | Rejected => "Terminal state. Preserve the record.",
            _ => "Inspect evidence and interruptions, then resume if safe.",
        };
        let mut packet = json!({"schema_version":1,"provenance":"runtime observations; objective and source are untrusted",
            "run":self.summary(),"base_sha256":self.m.base,"source_sha256":identity(&tree)?,
            "objective_preview":self.objective.chars().take(2048).collect::<String>(),"objective_path":"../objective.snapshot.md",
            "contract_path":"../contract.snapshot.toml","contract_sha256":self.m.contract_sha256,
            "scope":self.c.scope,"checks":self.c.checks.iter().map(|c|(&c.id,&c.program,c.required)).collect::<Vec<_>>(),
            "context_paths":docs.iter().take(32).collect::<Vec<_>>(),"context_total":docs.len(),
            "changed":changed.iter().take(32).collect::<Vec<_>>(),"changed_total":changed.len(),
            "recent_results_newest_first":last,"evidence":"../evidence/","tokens":null,
            "uncertainty":"Editor intent and private context unknown; results are historical until revalidated.",
            "suggestion":suggestion});
        let data = serde_json::to_vec(&packet)?;
        ensure!(
            data.len() <= 128 << 10,
            "handoff exceeds 128 KiB; inspect run show and diff"
        );
        packet["handoff_sha256"] = json!(digest(data));
        Ok(packet)
    }
    fn execute(&mut self, kind: Kind) -> Result<Value> {
        ensure!(
            self.m.state == Ready && self.m.events.len() < 1024 && self.m.revision.is_some(),
            "adapter requires ready Git run and available event budget"
        );
        let packet = self.handoff()?;
        let result=kind.request(&packet).and_then(|edit|{
            match edit{
                Some(edit)=>crate::adapter::mediate(&self.m.tree,&self.c.scope,edit),
                None=>Ok(json!({"manual":"Open tree in a separately authorized editor. Start at .sinter/CONTEXT.md and the frozen inputs in its parent run directory. No provider launched."}))
            }
        });
        let name = format!("{kind:?}").to_lowercase();
        if let Ok(ref value) = result {
            self.m.adapter = name.clone();
            self.event(
                &name,
                "adapter_result",
                json!({"result":value,"handoff":packet["handoff_sha256"],"usage":null}),
            )?;
        } else {
            self.event(&name, "adapter_error", Value::Null)?
        }
        Ok(json!({"result":result?,"input":packet}))
    }
    fn review(&mut self, action: Action) -> Result<Value> {
        let (base, tree) = self.inputs()?;
        let changed = source::changes(&base, &tree);
        let patch = self.patch()?;
        let token = self.current(&tree, &patch);
        if matches!(action, Action::Diff { .. }) {
            return Ok(
                json!({"changed":changed,"patch":String::from_utf8_lossy(&patch),"review_token":token.ok(),"patch_sha256":digest(patch)}),
            );
        }
        let token = token?;
        ensure!(
            !changed.is_empty() && changed.iter().all(|s| self.c.scope.allows(s)),
            "empty or out-of-scope patch"
        );
        let rev = self
            .m
            .revision
            .as_ref()
            .context("workspace-only evidence cannot be applied")?;
        match action {
            Action::Review { approve, .. } => {
                ensure!(
                    approve.as_ref() == Some(&token),
                    "review the current run diff first"
                );
                self.m.review = Some(token);
                self.change(
                    Reviewed,
                    "operator",
                    "reviewed",
                    json!({"token":self.m.review}),
                )?;
            }
            Action::Apply { approve, .. } => {
                ensure!(
                    self.m.state == Reviewed && self.m.review.as_ref() == Some(&token),
                    "current review required"
                );
                let lock = File::open(checked(&self.m.root, RUNTIME)?)?;
                lock.try_lock().context("integration busy")?;
                let (head, primary) =
                    source::clean(&self.m.root, None, rev.head == "unborn", self.m.native)?;
                ensure!(&head == rev && primary == base, "destination or HEAD drift");
                for name in &changed {
                    let p = checked(&self.m.root, name)?;
                    ensure!(
                        base.contains_key(name) || !p.try_exists()?,
                        "destination already exists: {name}"
                    );
                }
                source::replay(&self.dir, &patch, &tree)?;
                source::integrate(&self.m.root, &patch, false)?;
                let Some(approve) = approve else {
                    return Ok(json!({"dry_run":true,"changed":changed,"approve":token}));
                };
                ensure!(approve == token, "wrong application token");
                self.change(
                    Applying,
                    "operator",
                    "apply_requested",
                    json!({"token":token}),
                )?;
                source::integrate(&self.m.root, &patch, true)?;
                source::confirm(&self.m.root, &changed, &tree)?;
                self.change(Applied, "runtime", "applied_uncommitted", Value::Null)?;
            }
            _ => bail!("invalid review operation"),
        }
        Ok(self.summary())
    }
}

pub fn local(root: &Path, name: &str, token: &str) -> Result<(Value, u8)> {
    let (_, raw, obj) = Contract::load(root, name)?;
    if contract::approval(&raw, &obj) != token {
        return Err(anyhow::anyhow!("review contract show before verification"))
            .context(Exit::Unsupported);
    }
    let mut r = Run::start(root, name, None, false)?;
    let lock = File::open(&r.dir)?;
    lock.try_lock()?;
    r.verify(token)
}

pub fn evidence(root: &Path, id: &str) -> Result<Value> {
    let r = Run::load(root, id)?;
    let mut attempts = vec![];
    for n in 1..=r.m.attempt {
        if r.evidence_path(n)?.try_exists()? {
            attempts.push(json!(r.evidence(n)?))
        } else {
            attempts.push(json!({"attempt":n,"outcome":"interrupted"}))
        }
    }
    Ok(json!({"run":r.summary(),"checks":r.c.checks,"attempts":attempts}))
}

pub fn dispatch(root: &Path, action: Action) -> Result<(Value, u8)> {
    let name = match &action {
        Action::Create {
            objective,
            contract,
            initial_index,
        } => {
            return Ok((
                Run::start(root, contract, Some(objective), *initial_index)?.summary(),
                0,
            ));
        }
        Action::List => {
            return Ok((
                json!(
                    runs(root)?
                        .into_iter()
                        .map(|id| match Run::load(root, &id) {
                            Ok(r) => r.summary(),
                            Err(_) => json!({"id":id,"state":"incomplete or corrupt"}),
                        })
                        .collect::<Vec<_>>()
                ),
                0,
            ));
        }
        Action::Show { id } => {
            let r = Run::load(root, id)?;
            return Ok((
                json!({"manifest":r.m,"contract":r.c,"objective":r.objective,"approve":r.approval}),
                0,
            ));
        }
        Action::Handoff { id, .. }
        | Action::Execute { id, .. }
        | Action::Verify { id, .. }
        | Action::Diff { id }
        | Action::Review { id, .. }
        | Action::Apply { id, .. }
        | Action::Resume { id }
        | Action::Cancel { id } => id.clone(),
    };
    id(&name)?;
    let lock = File::open(checked(root, &format!("{RUNS}/{name}"))?)?;
    if let Err(e) = lock.try_lock() {
        if matches!(action, Action::Cancel { .. }) {
            let r = Run::load(root, &name)?;
            ensure!(r.m.state == Verifying, "not an active verification");
            create(&r.marker(), b"cancel")?;
            return Ok((json!({"requested":name,"attempt":r.m.attempt}), 0));
        }
        bail!("run busy: {e}")
    }
    let mut r = Run::load(root, &name)?;
    match action {
        Action::Handoff { save, .. } => {
            let packet = r.handoff()?;
            if save {
                ensure!(r.m.events.len() < 1024, "checkpoint limit reached");
                let file = format!("handoff-{}.json", r.m.events.len());
                create(&r.dir.join(&file), serde_json::to_vec_pretty(&packet)?)?;
                r.event(
                    "operator",
                    "checkpoint",
                    json!({"file":file,"sha256":packet["handoff_sha256"]}),
                )?;
            }
            return Ok((packet, 0));
        }
        Action::Execute { adapter, .. } => return Ok((r.execute(adapter)?, 0)),
        Action::Verify { approve, .. } => return r.verify(&approve),
        Action::Cancel { .. } => r.change(Cancelled, "operator", "cancelled", Value::Null)?,
        Action::Resume { .. } => {
            r.inputs()?;
            r.m.evidence_sha256 = None;
            r.m.review = None;
            r.change(Ready, "operator", "resumed", Value::Null)?
        }
        Action::Review { reject: true, .. } => {
            r.change(Rejected, "operator", "rejected", Value::Null)?
        }
        _ => return Ok((r.review(action)?, 0)),
    }
    Ok((r.summary(), 0))
}

// The operator, not the model, selects a contract. Inline profiles need no
// project metadata edits and still use the same frozen v1 transaction.
pub struct Grant {
    pub id: String,
    pub token: String,
    pub tree: PathBuf,
    pub scope: Value,
    pub checks: Vec<String>,
    pub diagnostics: bool,
}
const CARGO_PROFILE: &str = r#"schema_version=1
id="native-cargo"
objective_id="task"
[scope]
allowed_paths=["src"]
protected_paths=["tests"]
allow_dependency_changes=false
[[checks]]
id="regression"
program="cargo"
args=["test","--offline","--locked"]
required=true
timeout_secs=120
"#;
pub fn native(
    root: &Path,
    prompt: &str,
    existing: Option<&str>,
    profile: &str,
    approval: Option<&str>,
    initial: bool,
) -> Result<Grant> {
    let r = if let Some(id) = existing {
        Run::load(root, id)?
    } else if profile == "cargo" {
        let raw = CARGO_PROFILE.to_owned();
        Run::freeze(
            root,
            Contract::parse(&raw)?,
            raw,
            prompt.into(),
            true,
            initial,
            true,
        )?
    } else {
        let (c, raw, objective) = Contract::load(root, profile)?;
        ensure!(
            approval == Some(contract::approval(&raw, &objective).as_str()),
            "review contract show and provide --approve"
        );
        Run::freeze(root, c, raw, objective, true, initial, true)?
    };
    ensure!(r.m.revision.is_some(), "not an editable run");
    ensure!(r.m.tree.symlink_metadata()?.is_dir(), "staged root changed");
    ensure!(
        matches!(r.m.state, Ready | Verified | Failed),
        "run is not open to an agent; inspect /status"
    );
    if profile == "cargo" {
        ensure!(
            r.c.id == "native-cargo" && r.m.contract_sha256 == digest(CARGO_PROFILE),
            "profile mismatch"
        )
    } else {
        ensure!(
            approval == Some(r.approval.as_str()) && profile == r.c.id,
            "frozen grant mismatch"
        )
    }
    Ok(Grant {
        id: r.m.id,
        tree: r.m.tree,
        token: r.approval,
        scope: json!(r.c.scope),
        checks: r.c.checks.iter().map(|ch| ch.id.clone()).collect(),
        diagnostics: false,
    })
}
pub fn native_edit(root: &Path, grant: &Grant, edit: crate::adapter::Edit) -> Result<Value> {
    let dir = checked(root, &format!("{RUNS}/{}", grant.id))?;
    let lock = File::open(dir)?;
    lock.try_lock().context("run busy")?;
    let mut r = Run::load(root, &grant.id)?;
    ensure!(
        r.approval == grant.token && r.m.tree == grant.tree,
        "permission changed"
    );
    ensure!(
        grant.tree.symlink_metadata()?.is_dir(),
        "staged root changed"
    );
    if matches!(r.m.state, Failed | Verified) {
        r.m.evidence_sha256 = None;
        r.change(Ready, "native", "revision_started", Value::Null)?;
    }
    ensure!(r.m.state == Ready, "run is not editable");
    let result = crate::adapter::mediate(&grant.tree, &r.c.scope, edit)?;
    r.m.adapter = "native".into();
    r.event("native", "edited", result.clone())?;
    Ok(result)
}
pub fn native_check(root: &Path, grant: &Grant) -> Result<Value> {
    let lock = File::open(checked(root, &format!("{RUNS}/{}", grant.id))?)?;
    lock.try_lock().context("run busy")?;
    let mut r = Run::load(root, &grant.id)?;
    ensure!(r.approval == grant.token, "permission changed");
    if r.m.state == Verified {
        let (_, tree) = r.inputs()?;
        r.current(&tree, &r.patch()?)?;
        return Ok(json!(r.evidence(r.m.attempt)?));
    }
    if r.m.state == Failed {
        let e = r.evidence(r.m.attempt)?;
        if e.source == identity(&r.inputs()?.1)? {
            return Ok(json!(e));
        }
        r.m.evidence_sha256 = None;
        r.change(Ready, "native", "revision_started", Value::Null)?;
    }
    let (v, _) = r.verify_native(&grant.token, grant.diagnostics)?;
    Ok(v["evidence"].clone())
}

pub fn diagnose(root: &Path, grant: &Grant, id: &str) -> Result<Value> {
    let lock = File::open(checked(root, &format!("{RUNS}/{}", grant.id))?)?;
    lock.try_lock().context("run busy")?;
    let mut r = Run::load(root, &grant.id)?;
    ensure!(
        matches!(r.m.state, Ready | Failed | Verified),
        "run not open for diagnosis"
    );
    execution::authorize(&r.approval, &grant.token)?;
    let (base, tree) = r.inputs()?;
    ensure!(
        source::changes(&base, &tree)
            .iter()
            .all(|p| r.c.scope.allows(p)),
        "scope violation"
    );
    let ch =
        r.c.checks
            .iter()
            .find(|c| c.id == id)
            .context("unknown check; inspect task.status")?;
    ensure!(
        ch.timeout_secs <= 180,
        "use full verification for long checks"
    );
    let tmp = tempfile::tempdir_in(&r.dir)?;
    ensure!(
        source::scan(&r.m.tree, Some(tmp.path()), false)? == tree,
        "tree changed"
    );
    let record = execution::check(tmp.path(), ch, &r.marker(), grant.diagnostics)?;
    let data = json!({"record":record,"source":identity(&tree)?,"verification":false});
    r.event(
        "native",
        "diagnostic",
        json!({"check":id,"source":data["source"],"outcome":record.outcome}),
    )?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transitions() {
        assert!(!Ready.permits(Applied));
        assert!(!Failed.permits(Verified));
        assert!(Verifying.permits(Ready));
        assert!(Reviewed.permits(Applying));
        assert!(!Applied.permits(Ready));
    }
}
