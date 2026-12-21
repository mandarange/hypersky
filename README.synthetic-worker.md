# Synthetic Python worker

This is an **offline fixture only**. It converts one bounded JSON request into one fixed proposal and then exits.

- Rust must own approval, stop, deadline, retry, generation, duplicate, and effect checks.
- This fixture uses no network, vault, OS input, shell, arbitrary file or provider API. Python isolation flags are not an OS sandbox.
- Close stdin after one frame. Require integer version 1, positive u64 session, generation, request_id, attempt, preview, observation and deadline_ms (remaining budget only), role Control/Reasoning/Vision/Speech and model fixture-a/fixture-b. Only proposal is added.
- Rust must check every echoed field, EOF and successful exit before accepting a candidate within the original deadline. Never resend automatically. Invalidate approval on provider, model or transfer scope changes.
- The parent supplies stdin. One process accepts one request, with a 4-byte big-endian frame length and a maximum 65,536-byte UTF-8 JSON payload.
- Success writes one framed JSON proposal to stdout and exits `0`. Any malformed, duplicated, unknown, oversized, or extra request exits `2` without output.
- `-I` is required in the eventual Rust launcher. This PR does not add a launcher or an active application path.

Run the deterministic unit tests:

```sh
python3 -IB -m unittest discover -s tests -p 'synthetic_worker_test.py'
```

No model API, SDK, external package, key, cloud, subprocess chain, or real input is included.
