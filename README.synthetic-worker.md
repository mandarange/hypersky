# Synthetic Python worker

This is an **offline fixture only**. It converts one bounded JSON request into one fixed proposal and then exits.

- Rust must own approval, stop, deadline, retry, generation, duplicate, and effect checks.
- Python has no network, vault, OS input, shell, arbitrary file, or provider access.
- The parent supplies stdin. One process accepts one request, with a 4-byte big-endian frame length and a maximum 65,536-byte UTF-8 JSON payload.
- Success writes one framed JSON proposal to stdout and exits `0`. Any malformed, duplicated, unknown, oversized, or extra request writes only stderr and exits `2`.
- `-I` is required in the eventual Rust launcher. This PR does not add a launcher or an active application path.

Run the deterministic unit tests:

```sh
python3 -m unittest discover -s tests -p 'synthetic_worker_test.py'
```

No model API, SDK, external package, key, cloud, subprocess chain, or real input is included.
