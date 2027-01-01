# Decision: own the loop, reuse narrow execution engines

* Native synchronous provider trait with JSON role messages and callbacks,
  not a Pi subprocess or embedded agent framework. SSE is line-oriented;
  one blocking request at a time gives bounded state, but cancellation
  can wait on I/O. ureq 3.5.2 (MIT OR Apache-2.0) with rustls 0.23.46
  and webpki roots from the offline cache; no custom TLS or dependency on
  an installed OpenAI client. Wire fields checked against locally installed
  openai-node 7.59.0 (Apache-2.0), not a live provider.
* Versioned v1 session records alongside runs. One writer, bounded history,
  write intent before tools. Three gateway functions instead of embedding
  every schema. Sequential execution avoids conflicting workspace writes;
  no promise of parallelism or exactly-once external side effects.
* Reuse frozen TOML checks for approved command adapters, not dynamic code
  loading. Generated Cargo profile changes no shared policy. An optional
  native flag on the run manifest defaults false for v1 records; old readers
  with deny_unknown_fields should not open newer runs. Never downgrade
  runtime files in place.
* Use system FreeCAD as a separate LGPL-2.0-only packaged dependency,
  not a vendored kernel. Original fixed Python program embedded in Rust,
  numeric inputs only. A second sandbox sees only generated exports.
  No substituted mesh-only STEP, arbitrary macros or physical execution.
* No tracked machine configuration, no chat credential imports, no
  third-party source copied. No external license grant for Sinter chosen.
