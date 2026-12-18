"""Replay the actual metadata assertions on isolated data, never fetching variants."""
from pathlib import Path
import json
import sys
import textwrap
import subprocess
import tempfile
import tomllib

assert __debug__
yaml = Path('.github/workflows/discovery.yml').read_text()
body = textwrap.dedent(yaml.split("python3 -I - <<'PY'\n", 1)[1].split('\n          PY', 1)[0])
check = compile(body[body.index('root = Path'):], 'composition-check', 'exec')
raw, graph = [Path(arg).read_text() for arg in sys.argv[1:]]
external = dict(name='external', source='registry+test', kind=None)
variants = [
    lambda e, m, d: e['dependencies'].append(external),
    lambda e, m, d: e['dependencies'].append(dict(external, kind='dev')),
    lambda e, m, d: e['targets'].append(dict(kind=['custom-build'])),
    lambda e, m, d: e.update(features={'extra': []}),
    lambda e, m, d: e['targets'].append(dict(kind=['bin'])),
    lambda e, m, d: m['dependencies'].append(external),
    lambda e, m, d: d.update(optional=True),
    lambda e, m, d: d.update(rename='other'),
    lambda e, m, d: d.update(source='git+test'),
    lambda e, m, d: d.update(source='registry+test'),
    lambda e, m, d: d.update(target='cfg(unix)'),
    lambda e, m, d: d.update(path=str(Path.cwd() / 'crates/other')),
    lambda e, m, d: m.update(dependencies=[]),
    lambda e, m, d: d.update(features=['extra']),
    lambda e, m, d: d.update(kind='build'),
    lambda e, m, d: e['targets'][0].update(test=False),
    lambda e, m, d: e.update(id='substitute'),
]
for i in range(len(variants) + 2):
    meta, resolved = json.loads(raw), json.loads(graph)
    packages = {p['name']: p for p in meta['packages']}
    mock = packages['hypersky-mock']
    if i == len(variants) + 1:
        desktop = next(n for n in resolved['resolve']['nodes'] if n['id'] == packages['hypersky']['id'])
        next(d for d in desktop['deps'] if d['name'] == 'hypersky_emergency')['pkg'] = 'substitute'
    elif i:
        variants[i-1](packages['hypersky-emergency'], mock, mock['dependencies'][0])
    try:
        exec(check, dict(m=meta, resolved=resolved, Path=Path))
    except AssertionError:
        if not i:
            raise
        print(f'T{i:02}: rejected')
    else:
        if i:
            raise SystemExit(f'accepted T{i:02}')
with tempfile.TemporaryDirectory() as tmp:
    pin = Path('tests/s07/pins').read_text().splitlines()[0]
    assert pin.endswith('  Cargo.lock')
    for suffix in (b'', b'\n# modified\n'):
        Path(tmp, 'Cargo.lock').write_bytes(Path('Cargo.lock').read_bytes() + suffix)
        proc = subprocess.run(['shasum', '-a', '256', '-c', '-'], input=pin+'\n', cwd=tmp, text=True, capture_output=True)
        assert proc.returncode == int(bool(suffix))
print('T19: modified lock rejected')

# Replay the real manifest checks without tree/pin checks or executing a replacement main.
manifest_check = compile(body[body.index('host_manifest ='):body.index("print('S-07 metadata")],
                         'manifest-check', 'exec')
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    for crate in ('host-check', 'emergency', 'mock-supervisor'):
        path = Path('crates', crate, 'Cargo.toml')
        (root / path).parent.mkdir(parents=True)
        (root / path).write_bytes(path.read_bytes())
    desktop = Path('apps/desktop/Cargo.toml')
    (root / desktop).parent.mkdir(parents=True)
    original = desktop.read_text()
    (root / desktop).write_text(original)
    context = dict(root=root, tomllib=tomllib)
    exec(manifest_check, context)
    binary = original + '\n[[bin]]\nname="hypersky"\n'
    (root / desktop).write_text(binary + 'harness=true\ntest=true\n')
    exec(manifest_check, context)
    print('Desktop explicit true accepted')
    for case, option in [('D01', 'harness'), ('D02', 'test')]:
        (root / desktop).write_text(binary + f'{option}=false\n')
        try:
            exec(manifest_check, context)
        except SystemExit as exc:
            if str(exc) != f'hypersky: {option} must be true':
                raise
            print(f'{case}: {option}=false rejected without pins')
        else:
            raise SystemExit(f'accepted {case}: {option}=false')
    (root / desktop).write_text(original)
    for case, crate, target in [('R17', 'emergency', '[lib]'),
                                ('R18', 'emergency', '[[test]]\nname="mac_input_stop"'),
                                ('R33', 'mock-supervisor', '[lib]'),
                                ('R34', 'mock-supervisor', '[[test]]\nname="control"'),
                                ('V1', 'emergency', '[[test]]\nname="mac_input_stop"')]:
        path = Path('crates', crate, 'Cargo.toml')
        package = tomllib.loads(path.read_text())['package']['name']
        if case == 'V1':
            names = Path('tests/s07/names').read_text().split('\n\n')[2].splitlines()
            assert len(names) == 5
            stub = root / path.parent / 'tests/mac_input_stop.rs'
            stub.parent.mkdir()
            output = '\n'.join(f'test {name} ... ok' for name in names)
            stub.write_text('fn main() { println!("' + output + '"); }\n')
        for option in ('harness', 'test'):
            (root / path).write_text(f'{path.read_text()}\n{target}\n{option} = false\n')
            try:
                exec(manifest_check, context)
            except SystemExit as exc:
                if str(exc) != f'{package}: {option} must be true':
                    raise
                print(f'{case}: {option}=false rejected without pins')
            else:
                raise SystemExit(f'accepted {case}: {option}=false')
        (root / path).write_bytes(path.read_bytes())
