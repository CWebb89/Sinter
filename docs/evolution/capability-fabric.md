# One gateway, versioned operations

Run **sinter tools schema --json** for the machine-readable inventory.
Search by literal keyword, description or effect, then describe the exact
ID. Descriptors are built from code each time, not a writable project
registry or a cached grant. The table below comes from tools list on the
tested host, outside a transaction. Available means dispatchable in the
appropriate session, not that a particular file or revision exists.

| ID v1 | Effect | Base status |
|---|---|---|
| cad.plate | artifact | requires --plate |
| artifact.list | read | available |
| artifact.inspect | read | available |
| file.register | edit | needs transaction |
| check.run | check | needs transaction |
| artifact.compare | read | available |
| project.info | read | available |
| git.status | read | available |
| context.propose | edit | needs transaction |
| file.list | read | available |
| file.search | read | available |
| file.write | edit | needs transaction |
| file.patch | edit | needs transaction |
| check.verify | check | needs transaction |
| git.diff | diff | needs transaction |
| task.status | read | available |
| file.read | read | available |

The model sees search(query), describe(id) and invoke(id,version,args).
Example invocation payload:

```json
{"id":"file.read","version":1,"args":{"path":"src/main.rs","start":1,"end":30}}
```

[Broker::invoke](../../src/fabric.rs) validates the outer schema then
operation fields (closed objects, required keys, bounded strings, integer,
finite number, enum). Domain checks enforce actual scope; the deliberately
small validator is not arbitrary JSON Schema. Results are bounded objects,
not fully schema-validated output types. The event and role=tool record
carry call ID, capability, version, status, elapsed time and result or
error. Successful dispatch does **not** mean check success: inspect outcome
or valid. Up to eight calls assembled together run in order, not in parallel.
A write after another write needs the new digest; stale compare-and-swap
fails. No automatic side-effect retry or auth cache.

* Read: tracked Git paths or bounded non-Git traversal, staged sources
  and named portable Markdown. Common private names, hidden directories,
  traversal, symlinks and hardlinked reads denied. No general secret detector.
  file.search is literal, not semantic. Non-Git exclusions are explicit,
  not a full ignore parser. file.read allows 200 lines, 6000 characters
  and files up to 256 KiB. Results capped at 12 KiB. List/search are
  bounded; use prefixes. project.info reports bytes/lines/digest.
* Edit: file.write creates exclusively or replaces using expected_sha256;
  file.patch requires sha256, before and after, with a unique match.
  Existing parent required. context.propose records an unreviewed note,
  never publishes. file.register stores a staged UTF-8 snapshot.
* Execution: task.status lists effective scope/check IDs. check.run selects
  one frozen check of at most 180 s, diagnostic only. check.verify evaluates
  the whole gate. git.diff is bounded; operator review uses the full patch.
  There is no model-accessible shell, permission, acceptance or apply tool.
* Artifacts: cad.plate takes bore_mm under independent requirements.
  artifact.list returns revision IDs; inspect rehashes files; compare
  returns both measurements and a bore delta. See [CAD](cad-and-geometry.md).

To extend today, use a reviewed [contract](../contracts.md) as a command
manifest: fixed program and argv, no interpolated model strings, explicit
approval and the existing sandbox. For new typed capabilities add a registry
entry and matching dispatch arm, implement a restricted adapter, and test
policy denial and real output. No plugin loading, MCP connection or automatic
PATH scanning. Broader output schemas, parallel reads, semantic references
and a third-party extension format are not implemented.
