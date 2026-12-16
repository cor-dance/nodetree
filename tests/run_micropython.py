#!/usr/bin/env python3
"""Run nodetree's doctests and tests/test_tree.py on MicroPython.

MicroPython has no doctest or pytest, so this script does the parts that
need them on the host, with CPython:

1. CPython's doctest collects every example in the nodetree docstrings,
   from the CPython extension (build it first, as for pytest).
2. A MicroPython script is generated that runs each example as the REPL
   would: an expression's repr is printed, print() output is captured,
   and an exception is reported by type and message.
3. The results come back as one line per example, and doctest's own
   OutputChecker compares them with the expected output.

The test_* functions of tests/test_tree.py run on the device as well,
with a small stand-in for pytest.raises. test_doctests is skipped there,
because step 1-3 is that test.

Usage:
    python3 tests/run_micropython.py --unix path/to/micropython
    python3 tests/run_micropython.py --port /dev/ttyACM0   # needs mpremote

The exit status is 0 when everything passes.
"""

import argparse
import doctest
import json
import pathlib
import subprocess
import sys
import tempfile

import nodetree

TESTS = pathlib.Path(__file__).resolve().parent

# Runs on MicroPython. `CASES` is a list of (name, [source, ...]) and
# `TREE` is the source of tests/test_tree.py; both are filled in below.
DEVICE_PRELUDE = r'''
import sys

def _quote(s):
    # A JSON string literal, without relying on the json module.
    out = ['"']
    for c in s:
        o = ord(c)
        if c == '"' or c == '\\':
            out.append('\\' + c)
        elif o < 0x20:
            out.append('\\u%04x' % o)
        else:
            out.append(c)
    out.append('"')
    return ''.join(out)

def _emit(kind, name, index, text):
    sys.stdout.write('@@ %s %s %d %s\n' % (kind, name, index, _quote(text)))

def _exc_text(e):
    msg = str(e)
    name = type(e).__name__
    return name + ': ' + msg if msg else name

def _run_example(env, src):
    buf = []
    def _print(*args, sep=' ', end='\n'):
        buf.append(sep.join(str(a) for a in args) + end)
    env['print'] = _print
    try:
        try:
            code = compile(src, '<doctest>', 'eval')
        except SyntaxError:
            code = None
        if code is None:
            exec(src, env)
        else:
            value = eval(code, env)
            if value is not None:
                buf.append(repr(value) + '\n')
    except Exception as e:
        return 'exc', ''.join(buf), _exc_text(e)
    return 'out', ''.join(buf), ''

for name, examples in CASES:
    env = {'__name__': '__doctest__'}
    for i, src in enumerate(examples):
        kind, out, exc = _run_example(env, src)
        if kind == 'exc':
            _emit('exc', name, i, out + '\x00' + exc)
        else:
            _emit('out', name, i, out)

class _Raises:
    def __init__(self, exc):
        self.exc = exc
    def __enter__(self):
        return self
    def __exit__(self, kind, value, tb):
        if kind is None:
            raise AssertionError('DID NOT RAISE ' + self.exc.__name__)
        return issubclass(kind, self.exc)

class _Pytest:
    @staticmethod
    def raises(exc):
        return _Raises(exc)

sys.modules['pytest'] = _Pytest
# test_tree imports doctest at the top; only test_doctests uses it.
sys.modules['doctest'] = _Pytest
tree = {'__name__': 'test_tree'}
exec(TREE, tree)
for key in sorted(tree):
    if not key.startswith('test_') or key == 'test_doctests':
        continue
    try:
        tree[key]()
    except Exception as e:
        _emit('fail', key, 0, _exc_text(e))
    else:
        _emit('pass', key, 0, '')
sys.stdout.write('@@ done\n')
'''


def collect_doctests():
    """Return the nodetree doctests that pytest runs, in a stable order."""
    finder = doctest.DocTestFinder(exclude_empty=True)
    tests = finder.find(nodetree)
    return sorted((t for t in tests if t.examples), key=lambda t: t.name)


def device_script(tests):
    cases = [(t.name, [ex.source for ex in t.examples]) for t in tests]
    tree = (TESTS / "test_tree.py").read_text()
    return (
        "CASES = " + repr(cases) + "\n"
        + "TREE = " + repr(tree) + "\n"
        + DEVICE_PRELUDE
    )


def run(script, args):
    with tempfile.NamedTemporaryFile("w", suffix=".py", delete=False) as f:
        f.write(script)
        path = f.name
    if args.unix:
        cmd = [args.unix, path]
    else:
        cmd = [args.mpremote, "connect", args.port, "run", path]
    try:
        done = subprocess.run(cmd, capture_output=True, text=True, timeout=args.timeout)
        stdout, stderr = done.stdout, done.stderr
    except subprocess.TimeoutExpired as e:
        # Keep what arrived, so the report shows where the run stopped.
        stdout = (e.stdout or b"").decode("utf-8", "replace")
        stderr = (e.stderr or b"").decode("utf-8", "replace")
        stderr += "\ntimed out after %g seconds" % args.timeout
    finally:
        pathlib.Path(path).unlink()
    return stdout, stderr


def parse(stdout):
    """Map (kind, name, index) lines from the device into a dict."""
    results = {}
    finished = False
    for line in stdout.splitlines():
        if not line.startswith("@@ "):
            continue
        if line == "@@ done":
            finished = True
            continue
        _, kind, name, index, text = line.split(" ", 4)
        results[(name, int(index))] = (kind, json.loads(text))
    return results, finished


def check_example(example, result):
    """Return None when the device's result matches, else a message."""
    checker = doctest.OutputChecker()
    flags = doctest.ELLIPSIS
    if result is None:
        return "no result (the run stopped before this example)"
    kind, text = result
    if example.exc_msg is None:
        if kind == "exc":
            out, exc = text.split("\x00", 1)
            return "raised " + exc
        if checker.check_output(example.want, text, flags):
            return None
        return "expected %r, got %r" % (example.want, text)
    if kind != "exc":
        return "expected exception %r, got output %r" % (example.exc_msg, text)
    out, exc = text.split("\x00", 1)
    if checker.check_output(example.exc_msg, exc + "\n", flags):
        return None
    return "expected exception %r, got %r" % (example.exc_msg.strip(), exc)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    where = parser.add_mutually_exclusive_group(required=True)
    where.add_argument("--unix", help="path to a MicroPython unix binary")
    where.add_argument("--port", help="serial port of a MicroPython board")
    parser.add_argument("--mpremote", default="mpremote", help="mpremote command")
    parser.add_argument("--timeout", type=float, default=300.0)
    parser.add_argument("-v", "--verbose", action="store_true")
    args = parser.parse_args()

    tests = collect_doctests()
    stdout, stderr = run(device_script(tests), args)
    results, finished = parse(stdout)

    failures = 0
    examples = 0
    for test in tests:
        for i, example in enumerate(test.examples):
            examples += 1
            problem = check_example(example, results.get((test.name, i)))
            if problem is None:
                if args.verbose:
                    print("ok    %s[%d]" % (test.name, i))
                continue
            failures += 1
            print("FAIL  %s[%d]: %s" % (test.name, i, example.source.strip()))
            print("      " + problem)

    tree_names = sorted(
        name for (name, _), (kind, _) in results.items() if kind in ("pass", "fail")
    )
    tree_failures = 0
    for name in tree_names:
        kind, text = results[(name, 0)]
        if kind == "fail":
            tree_failures += 1
            print("FAIL  test_tree.%s: %s" % (name, text))
        elif args.verbose:
            print("ok    test_tree.%s" % name)

    if not finished:
        print("The run did not finish. Device output:")
        print(stdout[-2000:])
        print(stderr[-2000:])
    print(
        "doctests: %d of %d examples passed; test_tree: %d of %d passed"
        % (examples - failures, examples, len(tree_names) - tree_failures, len(tree_names))
    )
    return 0 if finished and failures == 0 and tree_failures == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
