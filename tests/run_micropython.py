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

The test_* functions of tests/test_tree.py and tests/test_lockstep.py run
on the device as well, with a small stand-in for pytest. test_doctests is
skipped there, because step 1-3 is that test. test_query.py and
test_schema.py need decimal and datetime, which MicroPython lacks: there the
doctests cover those types.

Usage:
    export PYTHONPATH=.    # this nodetree, not an installed one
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
TEST_FILES = ("test_tree", "test_lockstep")

# What MicroPython itself has no way to do.
SKIP = (
    "test_doctests",  # Steps 1 to 3.
    "test_single_module",  # Types have no __module__.
    # Files are read whole, not fed as they arrive.
    "test_document_asyncio_stream",
    "test_popping_the_open_element_is_safe",
    "test_stream_pops_while_reading",
)

# Decimals are floats on MicroPython, and dates and times are str.
STAND_INS = {
    "<class 'datetime.time'>\n": "<class 'str'>\n",
}

# Runs on MicroPython. `CASES` is a list of (name, [source, ...]) and
# `TESTS` is a list of (name, source) of test files; both are filled in below.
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
    def __init__(self, exc, match):
        self.exc = exc
        self.match = match
    def __enter__(self):
        return self
    def __exit__(self, kind, value, tb):
        if kind is None:
            raise AssertionError('DID NOT RAISE ' + self.exc.__name__)
        if self.match and self.match not in str(value):
            raise AssertionError('%r not in %r' % (self.match, str(value)))
        return issubclass(kind, self.exc)

def _parametrize(names, values):
    # A function has no attributes here, so the test becomes one that loops.
    def decorate(test):
        def run():
            for v in values:
                if ',' in names:
                    test(*v)
                else:
                    test(v)
        return run
    return decorate

class _Mark:
    parametrize = staticmethod(_parametrize)

class _Pytest:
    mark = _Mark

    @staticmethod
    def raises(exc, match=None):
        return _Raises(exc, match)

sys.modules['pytest'] = _Pytest
# test_tree imports doctest at the top; only test_doctests uses it.
sys.modules['doctest'] = _Pytest
for module, source in TESTS:
    env = {'__name__': module}
    exec(source, env)
    for key in sorted(env):
        if not key.startswith('test_') or key in SKIP:
            continue
        name = module + '.' + key
        try:
            env[key]()
        except Exception as e:
            _emit('fail', name, 0, _exc_text(e))
        else:
            _emit('pass', name, 0, '')
sys.stdout.write('@@ done\n')
'''


def collect_doctests():
    """Return the nodetree doctests that pytest runs, in a stable order."""
    finder = doctest.DocTestFinder(exclude_empty=True)
    tests = finder.find(nodetree)
    return sorted((t for t in tests if t.examples), key=lambda t: t.name)


def device_script(tests):
    cases = [(t.name, [ex.source for ex in t.examples]) for t in tests]
    files = [(n, (TESTS / (n + ".py")).read_text()) for n in TEST_FILES]
    return (
        "CASES = " + repr(cases) + "\n"
        + "TESTS = " + repr(files) + "\n"
        + "SKIP = " + repr(SKIP) + "\n"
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
        want = STAND_INS.get(example.want, example.want)
        if checker.check_output(want, text, flags):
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
            print("FAIL  %s: %s" % (name, text))
        elif args.verbose:
            print("ok    %s" % name)

    if not finished:
        print("The run did not finish. Device output:")
        print(stdout[-2000:])
        print(stderr[-2000:])
    print(
        "doctests: %d of %d examples passed; test files: %d of %d passed"
        % (examples - failures, examples, len(tree_names) - tree_failures, len(tree_names))
    )
    return 0 if finished and failures == 0 and tree_failures == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
