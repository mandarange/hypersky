#!/usr/bin/env python3
"""Offline synthetic worker. Rust owns approval, timing, retries, and effects."""
from __future__ import annotations

import json
import struct
import sys

MAX_FRAME = 65_536
VERSION = 1
ROLES = {"Control", "Reasoning", "Vision", "Speech"}
MODELS = {"fixture-a", "fixture-b"}
REQUEST_KEYS = {
    "version", "session", "generation", "request_id", "attempt", "role",
    "model", "preview", "observation", "deadline_ms",
}
PROPOSALS = {
    ("Control", "fixture-a"): "stop-request",
    ("Reasoning", "fixture-a"): "plan-preview",
    ("Vision", "fixture-a"): "element-preview",
    ("Speech", "fixture-a"): "transcript-preview",
    ("Control", "fixture-b"): "stop-request-alt",
    ("Reasoning", "fixture-b"): "plan-preview-alt",
    ("Vision", "fixture-b"): "element-preview-alt",
    ("Speech", "fixture-b"): "transcript-preview-alt",
}


def fail(message: str) -> int:
    # Deliberately stderr only. Rust must treat all non-zero exits as no proposal.
    sys.stderr.write(message + "\n")
    return 2


def read_frame() -> bytes | None:
    header = sys.stdin.buffer.read(4)
    if header == b"":
        return None
    if len(header) != 4:
        raise ValueError("truncated length")
    size = struct.unpack(">I", header)[0]
    if size < 2 or size > MAX_FRAME:
        raise ValueError("invalid length")
    payload = sys.stdin.buffer.read(size)
    if len(payload) != size:
        raise ValueError("truncated payload")
    if sys.stdin.buffer.read(1) != b"":
        raise ValueError("multiple requests")
    return payload


def parse_object(payload: bytes) -> dict[str, object]:
    def pairs(items: list[tuple[str, object]]) -> dict[str, object]:
        result: dict[str, object] = {}
        for key, value in items:
            if key in result:
                raise ValueError("duplicate field")
            result[key] = value
        return result

    value = json.loads(payload.decode("utf-8"), object_pairs_hook=pairs)
    if not isinstance(value, dict):
        raise ValueError("object required")
    if set(value) != REQUEST_KEYS:
        raise ValueError("unexpected fields")
    return value


def positive_int(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool) and value > 0


def validate(request: dict[str, object]) -> None:
    if request["version"] != VERSION:
        raise ValueError("unsupported version")
    for field in ("session", "generation", "request_id", "attempt", "preview", "observation", "deadline_ms"):
        if not positive_int(request[field]):
            raise ValueError("invalid numeric field")
    if request["role"] not in ROLES or request["model"] not in MODELS:
        raise ValueError("unsupported role or model")


def main() -> int:
    try:
        payload = read_frame()
        if payload is None:
            return 0
        request = parse_object(payload)
        validate(request)
        response = dict(request)
        response["proposal"] = PROPOSALS[(request["role"], request["model"])]
        encoded = json.dumps(response, ensure_ascii=True, separators=(",", ":")).encode("utf-8")
        if len(encoded) > MAX_FRAME:
            return fail("response too large")
        sys.stdout.buffer.write(struct.pack(">I", len(encoded)) + encoded)
        sys.stdout.buffer.flush()
        return 0
    except (UnicodeDecodeError, json.JSONDecodeError, ValueError, KeyError) as error:
        return fail(str(error))


if __name__ == "__main__":
    raise SystemExit(main())
