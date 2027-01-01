#!/usr/bin/env python3
"""Move Wega to new module tags: bump-module.py MODULE=TAG [MODULE=TAG...]

Example: bump-module.py wega-css=v0.2.0 wega-layout=v0.1.1
Give every module that changed in one command. A module that depends on a changed one
needs its own new tag first; docs/modules.md has the order.
"""
import argparse
import subprocess
import sys

from wega_modules import MODULES, PIN, ROOT, WORKSPACES, pinned_files


def rewrite(text, tags):
    return PIN.sub(lambda match: match[1] + tags.get(match[2], match[3]) + match[4], text)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('pins', nargs='+', metavar='MODULE=TAG')
    args = parser.parse_args(argv)
    tags = dict(pin.partition('=')[::2] for pin in args.pins)
    for module, tag in tags.items():
        if module not in MODULES or not tag.startswith('v'):
            parser.error(f'expected MODULE=vX.Y.Z with a module of {", ".join(MODULES)}')
    if (ROOT / '.cargo/modules.toml').exists():
        parser.error('run scripts/local-modules.py off first')
    for path in pinned_files():
        text = path.read_text(encoding='utf-8')
        path.write_text(rewrite(text, tags), encoding='utf-8', newline='\n')
    for manifest in WORKSPACES:
        subprocess.run(['cargo', 'metadata', '--format-version', '1', '--manifest-path', str(ROOT / manifest)],
                       cwd=ROOT, check=True, stdout=subprocess.DEVNULL)
    return subprocess.run([sys.executable, str(ROOT / 'scripts/check-module-versions.py')]).returncode


if __name__ == '__main__':
    sys.exit(main())
