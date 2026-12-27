"""Runs the tests of the web page and compares each file with its numbers. Python 3.9+, standard library only.

  python3 -I tests/frontend/check.py              run every file with Node and judge its results
  python3 -I tests/frontend/check.py --self-test  prove that the judge catches lost, skipped and unreadable results

Node also ends well when tests are skipped, and it counts a file without tests as one passed test. So every file has
its exact number here. Both workflows use this list. A pull request that adds tests changes the number with them.
"""
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FOLDER = 'tests/frontend'
EXPECTED = {
    'web-i18n': 44,
    'agent-cursors': 74,
    'command-intake': 39,
}
COUNT = re.compile(r'# (?:tests|pass|fail|cancelled|skipped|todo)\b.*')


def summary(number):
    """The lines at the end of a run in which every test passed."""
    return [f'# tests {number}', f'# pass {number}', '# fail 0', '# cancelled 0', '# skipped 0', '# todo 0']


def result_problem(log, number):
    """What is wrong with the output of one file, or nothing. It must hold exactly one summary."""
    lines = [line for line in log.split('\n') if COUNT.fullmatch(line)]
    return None if lines == summary(number) else f'{lines} instead of {number} passed tests'


def file_problems(names):
    """The test files without a number, and the numbers without a test file."""
    return ([f'{name}: this file has no number' for name in sorted(names - set(EXPECTED))]
            + [f'{name}: this file is missing' for name in sorted(set(EXPECTED) - names)])


def check():
    problems = file_problems({path.name[:-len('.test.mjs')] for path in (ROOT / FOLDER).glob('*.test.mjs')})
    for name, number in EXPECTED.items():
        run = subprocess.run(['node', '--test', '--test-reporter=tap', f'{FOLDER}/{name}.test.mjs'], cwd=ROOT,
                             stdout=subprocess.PIPE, encoding='utf-8')
        print(run.stdout, end='', flush=True)
        if run.returncode:
            problems.append(f'{name}: Node ended with {run.returncode}')
        if problem := result_problem(run.stdout, number):
            problems.append(f'{name}: {problem}')
    if problems:
        raise SystemExit('\n'.join(problems))
    print(f'{len(EXPECTED)} files with {sum(EXPECTED.values())} tests passed')


def self_test():
    good = '\n'.join(['TAP version 13', '# Subtest: x', 'ok 1 - x', '1..3', *summary(3), '# duration_ms 1.5', ''])
    # (old text, new text). The number stays 3.
    cases = [
        ('# tests 3\n# pass 3', '# tests 2\n# pass 2'),  # one test is gone
        ('# tests 3\n# pass 3', '# tests 4\n# pass 4'),  # one test is new
        ('# tests 3\n# pass 3', '# tests 1\n# pass 1'),  # a file without tests
        ('# pass 3\n# fail 0', '# pass 2\n# fail 1'),
        ('# pass 3\n# fail 0\n# cancelled 0', '# pass 2\n# fail 0\n# cancelled 1'),
        ('# skipped 0', '# skipped 1'),
        ('# pass 3\n# fail 0\n# cancelled 0\n# skipped 0', '# pass 2\n# fail 0\n# cancelled 0\n# skipped 1'),
        ('# todo 0', '# todo 1'),
        ('# skipped 0\n', ''),  # a line is gone
        ('# pass 3', '# pass three'),
        (good, good + good),  # two summaries
        (good, ''),
    ]
    bad = [('must pass', result_problem(good, 3))] if result_problem(good, 3) else []
    bad += [case for case in cases if case[0] not in good or not result_problem(good.replace(*case), 3)]
    names = set(EXPECTED)
    bad += [('must pass', file_problems(names))] if file_problems(names) else []
    bad += [('files', x) for x in (names | {'other'}, names - {'web-i18n'}, set()) if not file_problems(x)]
    if bad:
        raise SystemExit(f'self-test failed: {bad}')
    print(f'self-test: {len(cases) + 3} bad results caught, 2 good ones passed')


if __name__ == '__main__':
    if sys.argv[1:] == ['--self-test']:
        self_test()
    elif not sys.argv[1:]:
        check()
    else:
        raise SystemExit(__doc__)
