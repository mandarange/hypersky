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


def read_frame() -> bytes:
    header = sys.stdin.buffer.read(4)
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
    return type(value) is int and 0 < value < 2**64


def validate(request: dict[str, object]) -> str:
    if not positive_int(request["version"]) or request["version"] != VERSION:
        raise ValueError("unsupported version")
    for field in ("session", "generation", "request_id", "attempt", "preview", "observation", "deadline_ms"):
        if not positive_int(request[field]):
            raise ValueError("invalid numeric field")
    role, model = request["role"], request["model"]
    if not isinstance(role, str) or not isinstance(model, str):
        raise ValueError("invalid role or model type")
    if role not in ROLES or model not in MODELS:
        raise ValueError("unsupported role or model")
    return PROPOSALS[(role, model)]


def main() -> int:
    try:
        request = parse_object(read_frame())
        response = dict(request)
        response["proposal"] = validate(request)
        encoded = json.dumps(response, ensure_ascii=True, separators=(",", ":")).encode("utf-8")
        if len(encoded) > MAX_FRAME:
            return 2
        sys.stdout.buffer.write(struct.pack(">I", len(encoded)) + encoded)
        sys.stdout.buffer.flush()
        return 0
    except (ValueError, RecursionError, OSError):
        # Never expose parser diagnostics or untrusted input.
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
