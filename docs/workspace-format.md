# Workspace v1

Use an existing directory. init targets it exactly, never an ancestor.
Other workspace commands choose the nearest .sinter, stopping at a nested
Git boundary. --root PATH overrides discovery. Select physical directories;
the root is canonicalized. Names are case sensitive. Paths beneath it must
be normal UTF-8 relative paths without dot components, .git, backslashes,
repeated separators, controls or symlinks. IDs: 1–64 ASCII letters, digits,
underscore or hyphen.

Share these .sinter files deliberately:

| Path | Owner / meaning |
|---|---|
| CONTEXT.md | Human navigation map, untrusted instructions |
| project.toml | schema_version = 1, no extra fields |
| context/ | Reviewed knowledge and component notes |
| objectives/ | Desired behavior, ID.md |
| contracts/ | Reviewable command intent, ID.toml |
| decisions/ | Human tradeoffs, cite source |
| verification/ | Reproduction guidance, not results |
| checkpoints/ | Curated progress, not state transitions |
| .gitignore | New template excludes /runtime/ |

Each namespace has CONTEXT.md. init preflights and adds only missing files,
including runtime/schema.json (schema_version 1), runs/ and locks/. Re-run
init after cloning. Existing files, including welcome-only maps and ignores,
are not rewritten. Review any existing ignore yourself; check
`git check-ignore -v .sinter/runtime/schema.json` before staging anything.
Never track runtime. Native sessions add runtime/sessions/ID/state.json
and optional artifacts/a-NNN/ revisions. Their [retention and transfer
scope](evolution/native-agent.md) are distinct from portable context. Actual locks are on open directory handles, not PID files.

For the prototype, run status then init. This adds missing canonical
objectives/verification paths without guessing ownership of stray .siter/
or sinter/ directories. Compare and migrate notes manually after a backup.
Unknown schemas and malformed configuration block initialization. There
is no destructive migration; back up before any future conversion.

## Navigate without loading everything into a model

```
sinter objective new refactor --text 'Preserve the public API.'
sinter objective list
sinter context list
sinter context export CONTEXT.md objectives/refactor.md
sinter context show context/CONTEXT.md
sinter context propose api --source src/lib.rs --text 'Public interface; confirm with tests.'
sinter context proposal api
sinter context accept api --approve DIGEST
sinter context validate
```

List/index scans Markdown, sorted by path, no stored index. 1,024 entries,
4 MiB total, 256 KiB per document; export selects up to 64 documents and
256 KiB. A line `Source: src/lib.rs sha256:HEX` checks bytes, not truth.
At most 32 citations per note. Missing/changed references fail validation;
unversioned links are labeled. Proposals remain local in runtime until
explicit acceptance of a digest with matching sources. New notes only.
Authorship labels in Markdown are not authentication.
