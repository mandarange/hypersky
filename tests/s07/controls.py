"""Check exact names separately per harness (some share a test name)."""
from pathlib import Path
import re
import subprocess

suites = [group.splitlines() for group in Path('tests/s07/names').read_text().split('\n\n')]
assert __debug__ and list(map(len, suites)) == [6, 8, 5, 36, 2, 14, 3, 4, 3, 4, 21]
targets = ['hypersky', 'hypersky_emergency', 'mac_input_stop', 'hypersky_host_check',
           'hypersky_mock', 'control', 'effects', 'journal', 'origin', 'policy', 'decision_boundary']
verified = 0
for name, expected in zip(targets, suites, strict=True):
    if name == 'hypersky':
        package, target = name, ['--bin', name]
    elif name.startswith('hypersky_'):
        package, target = name.replace('_', '-'), ['--lib']
    else:
        package = 'hypersky-emergency' if name == 'mac_input_stop' else 'hypersky-mock'
        target = ['--test', name]
    cmd = ['cargo', 'test', '--locked', '--target', 'aarch64-apple-darwin', '-p', package, *target]
    if package == 'hypersky-host-check':
        cmd.append('--no-default-features')
    assert len(set(expected)) == len(expected)
    for flag in ['--list', '--test-threads=1']:
        print(*cmd, '--', flag, flush=True)
        result = subprocess.run([*cmd, '--', flag], check=True, text=True, capture_output=True)
        assert not re.search(r'^(?:test |running |\S+: test$)', result.stderr, re.M)
        print(result.stdout, flush=True)
        lines = [line for line in result.stdout.splitlines() if line]
        n = len(expected)
        if flag == '--list':
            assert lines.pop() == f'{n} tests, 0 benchmarks'
            assert sorted(lines) == sorted(f'{t}: test' for t in expected)
        else:
            assert lines.pop(0) == f'running {n} tests'
            assert re.fullmatch(rf'test result: ok\. {n} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in [0-9.]+s', lines.pop())
            assert sorted(lines) == sorted(f'test {t} ... ok' for t in expected)
    verified += n
if (verified, len(targets)) != (106, 11):
    raise SystemExit('Incomplete composition')
print(f'Verified {verified} tests in {len(targets)} harnesses')
