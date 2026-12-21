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
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False, timeout=5, env={},
    )


def decode(output: bytes) -> dict[str, object]:
    size = struct.unpack(">I", output[:4])[0]
    assert size == len(output) - 4
    return json.loads(output[4:])


class SyntheticWorkerTests(unittest.TestCase):
    def reject(self, data: bytes):
        result = run(data)
        self.assertEqual((result.returncode, result.stdout, result.stderr), (2, b"", b""))

    def test_invalid_field_types(self):
        for value in (True, 1.0, 2, None, "1"):
            self.reject(frame(request(version=value)))
        for change in (dict(role=[]), dict(model={}), dict(model="file:///x"),
                       dict(session=2**64), dict(attempt=True), dict(deadline_ms=-1)):
            self.reject(frame(request(**change)))

    def test_malformed_frames(self):
        packet = frame(request())
        for data in (b"", packet[:3], packet[:-1], packet + b"x", bytes(4)):
            self.reject(data)
        for body in (b"{\xff}", b"[" * 5000 + b"]" * 5000,
                     b'{"version":1,' + packet[5:]):
            self.reject(struct.pack(">I", len(body)) + body)

    def test_all_fixtures_and_max_frame(self):
        for role, proposal in (("Control", "stop-request"), ("Reasoning", "plan-preview"),
                               ("Vision", "element-preview"), ("Speech", "transcript-preview")):
            for model, suffix in (("fixture-a", ""), ("fixture-b", "-alt")):
                value = request(role=role, model=model, session=2**64 - 1)
                body = frame(value)[4:].ljust(65536)
                result = run(struct.pack(">I", len(body)) + body)
                self.assertEqual((result.returncode, result.stderr), (0, b""))
                self.assertEqual(decode(result.stdout), dict(value, proposal=proposal + suffix))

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
