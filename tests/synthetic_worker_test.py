from __future__ import annotations

import json
import struct
import subprocess
import sys
from pathlib import Path
import unittest

WORKER = Path(__file__).parents[1] / "tools" / "synthetic_worker.py"


def frame(value: object) -> bytes:
    payload = json.dumps(value, separators=(",", ":")).encode()
    return struct.pack(">I", len(payload)) + payload


def request(**overrides: object) -> dict[str, object]:
    value: dict[str, object] = {
        "version": 1, "session": 1, "generation": 2, "request_id": 3,
        "attempt": 1, "role": "Reasoning", "model": "fixture-a",
        "preview": 4, "observation": 5, "deadline_ms": 100,
    }
    value.update(overrides)
    return value


def run(payload: bytes) -> subprocess.CompletedProcess[bytes]:
    return subprocess.run(
        [sys.executable, "-I", str(WORKER)], input=payload,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False,
    )


def decode(output: bytes) -> dict[str, object]:
    size = struct.unpack(">I", output[:4])[0]
    assert size == len(output) - 4
    return json.loads(output[4:])


class SyntheticWorkerTests(unittest.TestCase):
    def test_valid_fixture_is_one_synthetic_proposal(self):
        result = run(frame(request()))
        self.assertEqual(result.returncode, 0)
        self.assertEqual(decode(result.stdout)["proposal"], "plan-preview")
        self.assertEqual(result.stderr, b"")

    def test_duplicate_field_is_rejected(self):
        raw = b'{"version":1,"version":1}'
        result = run(struct.pack(">I", len(raw)) + raw)
        self.assertEqual(result.returncode, 2)
        self.assertEqual(result.stdout, b"")

    def test_unknown_field_is_rejected(self):
        value = request(extra="no")
        result = run(frame(value))
        self.assertEqual(result.returncode, 2)
        self.assertEqual(result.stdout, b"")

    def test_oversized_frame_is_rejected_before_payload_read(self):
        result = run(struct.pack(">I", 65_537))
        self.assertEqual(result.returncode, 2)
        self.assertEqual(result.stdout, b"")

    def test_second_request_is_rejected(self):
        result = run(frame(request()) + frame(request(request_id=9)))
        self.assertEqual(result.returncode, 2)
        self.assertEqual(result.stdout, b"")

    def test_bad_role_and_non_positive_deadline_are_rejected(self):
        for value in (request(role="Input"), request(deadline_ms=0)):
            result = run(frame(value))
            self.assertEqual(result.returncode, 2)
            self.assertEqual(result.stdout, b"")
