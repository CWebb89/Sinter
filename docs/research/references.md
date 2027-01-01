# Reference audit
* https://github.com/earendil-works/pi — local @earendil-works/pi-coding-agent
  1.12.0, package metadata MIT, upstream commit unknown. Checked README,
  docs/json.md and the installed CLI entry --version/--help under read-only,
  network-isolated bubblewrap with empty home. JSON mode is an LF-framed
  session header and events, RPC is bidirectional; neither alone is a trust
  boundary. Keep manual sessions independent. No Pi code copied.
* https://github.com/yologdev/yoagent — no cached crate found. Version,
  license and APIs unverified; evaluate a pinned optional bridge only after
  checking tool mediation. Do not assume provider compatibility.
* https://github.com/RinDig/Interpretable-Context-Methodology and
  https://arxiv.org/abs/2603.16021 — versions, contents and licenses unverified.
  From the supplied brief: prefer local navigation over compulsory prompt loading.
* No external queries, downloads, real model calls or charges authorized.
  All runtime logic original; dependency versions fixed by Cargo.lock.
