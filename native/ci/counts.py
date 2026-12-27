"""Compares the results of `cargo test` with a table. Python 3.9+, standard library only.

  python3 -I native/ci/counts.py LOG < TABLE   judge one run. LOG is its whole output, stdout and stderr
  python3 -I native/ci/counts.py --self-test   prove that the judge catches lost, ignored and unreadable results

Cargo also ends well when tests are ignored or gone. So the table has one line for every target that has to run: its
name, its source file or `doc` for the examples in the comments, how many tests pass and how many are ignored. No test
may fail or be filtered out. A target that is missing, not in the table or there twice is a failure too, and so is a
line that cannot be read. Only the numbers are compared, not the names of the tests.
"""
import re
import sys
from pathlib import Path

HEADER = re.compile(r' +(?:Running (?:unittests )?(?P<source>\S+) \((?:.*/)?(?P<name>[^/]+)-[0-9a-f]{16}\)'
                    r'|Doc-tests (?P<doc>\S+))')
LIKE_HEADER = re.compile(r'\s*(?:Running|Doc-tests)\s')
RESULT = re.compile(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out; '
                    r'finished in \S+')
ROW = re.compile(r'(\S+ \S+) (\d+) (\d+)')


def read(log):
    """The results as (target, numbers), and what could not be read."""
    results, problems, target = [], [], None
    for line in log.split('\n'):
        if header := HEADER.fullmatch(line):
            if target:
                problems.append(f'{target}: has no result')
            target = f"{header['doc']} doc" if header['doc'] else f"{header['name']} {header['source']}"
        elif line.startswith('test result:'):
            result = RESULT.fullmatch(line)
            if target and result:
                results.append((target, tuple(map(int, result.groups()))))
            else:
                problems.append(f'{target}: cannot be read: {line!r}')
            target = None
        elif LIKE_HEADER.match(line):
            problems.append(f'cannot be read: {line!r}')
    if target:
        problems.append(f'{target}: has no result')
    return results, problems


def count_problems(log, table):
    results, problems = read(log)
    wanted = {}
    for line in table.splitlines():
        row = ROW.fullmatch(line)
        if not row or row[1] in wanted:
            problems.append(f'the table cannot be read: {line!r}')
        else:
            wanted[row[1]] = (int(row[2]), 0, int(row[3]), 0, 0)
    if not wanted:
        problems.append('the table is empty')
    for target in sorted(set(wanted) | {target for target, _ in results}):
        numbers = [found for name, found in results if name == target]
        if target not in wanted:
            problems.append(f'{target}: is not in the table')
        elif numbers != [wanted[target]]:
            problems.append(f'{target}: {numbers} instead of {[wanted[target]]}')
    return problems


def sample(header, passed, ignored):
    return (f'{header}\n\nrunning {passed + ignored} tests\n\ntest result: ok. {passed} passed; 0 failed; '
            f'{ignored} ignored; 0 measured; 0 filtered out; finished in 0.01s\n\n')


TABLE = 'a src/lib.rs 5 2\nb tests/b.rs 3 0\na doc 0 0\n'
FIRST = sample('     Running unittests src/lib.rs (/x/target/debug/deps/a-0123456789abcdef)', 5, 2)
SECOND = sample('     Running tests/b.rs (/x y/build/a/01/out/b-fedcba9876543210)', 3, 0)
THIRD = sample('   Doc-tests a', 0, 0)
GOOD = f'   Compiling a v0.1.0 (/x)\n    Finished `test` profile in 1.56s\n{FIRST}{SECOND}{THIRD}'
# (old text, new text, what the judge must say)
CASES = [
    ('5 passed; 0 failed; 2 ignored', '4 passed; 0 failed; 2 ignored', 'a src/lib.rs: [(4, 0, 2, 0, 0)]'),
    ('5 passed; 0 failed; 2 ignored', '4 passed; 0 failed; 3 ignored', 'a src/lib.rs: [(4, 0, 3, 0, 0)]'),
    ('3 passed; 0 failed; 0 ignored', '4 passed; 0 failed; 0 ignored', 'b tests/b.rs: [(4, 0, 0, 0, 0)]'),
    ('3 passed; 0 failed', '3 passed; 1 failed', 'b tests/b.rs: [(3, 1, 0, 0, 0)]'),
    ('ok. 3 passed; 0 failed', 'FAILED. 2 passed; 1 failed', 'b tests/b.rs: cannot be read'),
    ('0 measured; 0 filtered', '0 measured; 1 filtered', 'a src/lib.rs: [(5, 0, 2, 0, 1)]'),
    ('0 measured', '1 measured', 'a src/lib.rs: [(5, 0, 2, 1, 0)]'),
    (SECOND, '', 'b tests/b.rs: [] instead of'),
    (THIRD, '', 'a doc: [] instead of'),
    (SECOND, SECOND + SECOND, 'b tests/b.rs: [(3, 0, 0, 0, 0), (3, 0, 0, 0, 0)]'),
    (THIRD, THIRD + SECOND.replace('b.rs', 'c.rs').replace('b-', 'c-'), 'c tests/c.rs: is not in the table'),
    ('/deps/a-', '/deps/c-', 'c src/lib.rs: is not in the table'),
    ('-fedcba9876543210', '', "cannot be read: '     Running tests/b.rs"),
    (SECOND.split('\n')[0], '', 'None: cannot be read'),
    ('test result: ok. 3', 'ok. 3', 'b tests/b.rs: has no result'),
    (THIRD, '   Doc-tests a\n', 'a doc: has no result'),
    ('3 passed; ', '', 'b tests/b.rs: cannot be read'),
    (GOOD, '', 'a doc: [] instead of'),
]
BAD_TABLES = ['', TABLE + 'a doc 0 0\n', TABLE + '\n', TABLE + 'c doc x 0\n', TABLE + 'c doc 0\n']


def self_test():
    bad = [('must pass', count_problems(GOOD, TABLE))] if count_problems(GOOD, TABLE) else []
    for old, new, says in CASES:
        problems = count_problems(GOOD.replace(old, new), TABLE)
        if old not in GOOD or not any(says in problem for problem in problems):
            bad.append((old, new, says, problems))
    bad += [('table', table) for table in BAD_TABLES
            if not any(problem.startswith('the table') for problem in count_problems(GOOD, table))]
    if bad:
        raise SystemExit(f'self-test failed: {bad}')
    print(f'self-test: {len(CASES) + len(BAD_TABLES)} bad results caught, 1 good one passed')


if __name__ == '__main__':
    if sys.argv[1:] == ['--self-test']:
        self_test()
    elif len(sys.argv) == 2:
        table = sys.stdin.read()
        if found := count_problems(Path(sys.argv[1]).read_text(encoding='utf-8'), table):
            raise SystemExit('\n'.join(found))
        print(f'{len(table.splitlines())} targets have the numbers of the table')
    else:
        raise SystemExit(__doc__)
