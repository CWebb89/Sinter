# Contracts v1

[Complete example](../examples/fix.toml). Save under .sinter/contracts/ID.toml.
Run `sinter contract validate ID` or `sinter contract show ID` to inspect
the objective, actual commands, scope and approval digest. Validate parses,
it never executes. Always review interpreter arguments: a structured command
may still run arbitrary project code in its sandbox.

Required fields only; no additional tables or keys:

* schema_version = 1, id matching filename, objective_id naming nonempty
  .sinter/objectives/ID.md. Each input ≤256 KiB UTF-8.
* [scope] allowed_paths (nonempty), protected_paths (possibly empty),
  allow_dependency_changes (boolean). Arrays are literal relative paths;
  a prefix matches whole components. Protected wins. .sinter and .gitmodules
  are always denied in transactional changes, as are unsafe paths.
  When false, the dependency flag blocks Cargo.toml, *.lock, package.json,
  package-lock.json, requirements.txt, pyproject.toml, go.mod and go.sum.
  This is not detection of all ways of changing dependencies.
* 1–32 [[checks]] with unique id, bare program, args array of strings
  (≤256 each ≤8192 bytes, no NUL), required boolean, timeout_secs integer
  1–600, sum ≤1800. At least one required. Every required check must
  actually pass, and integration always needs review; no mutable acceptance
  toggles. Optional failures stay visible. Protect independent tests explicitly;
  a passing modified test alone proves little.

Example dependency-free Rust gate with trusted sysroot exposed (see security):

```toml
[[checks]]
id = "test"
program = "cargo"
args = ["test", "--locked", "--offline"]
timeout_secs = 120
required = true
```

This is an example, not an assertion that a given project builds in the
sandbox. Each check starts clean. Use vendored sources; no host Cargo cache.

The approval value binds the raw contract and objective hashes, not a grant
from the repository. Check the frozen version via run show. For non-Git use
`sinter verify --contract ID --approve DIGEST`. This copies all regular
project files except top-level .git, target and .sinter/runtime, **including
untracked and ignored files**. Inspect for private inputs first. It has no
prior baseline, so it checks behavior, not what changed before invocation.
Its evidence cannot be applied.

Evidence is versioned JSON: run, attempt, time, source, patch and frozen
input hashes, backend/environment, changed paths, violations, records
and aggregate outcome. A record references the command by check ID; evidence
show includes the commands. Outcomes: passed, failed, unavailable, timed_out,
skipped, cancelled, invalidated. Missing tools are unavailable; failure inside
an already launched sandbox, including setup failure, may report failed.
Scope invalidation launches no checks. Output metadata is not a success signal. Native --diagnostics includes
filtered excerpts; see [security](security.md). check.run selects a frozen
diagnostic by ID but cannot replace full verification. Native task mode
also supports an inline --cargo profile without writing shared TOML.
