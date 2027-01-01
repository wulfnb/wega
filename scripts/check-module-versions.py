#!/usr/bin/env python3
"""Require one version of every module repository across Wega.

Two tags of one module in a build are two incompatible copies of its types. The
desktop app and the page worker have separate lockfiles but speak one protocol, so
they must also agree with each other.
"""
import re
import sys
import tomllib

from wega_modules import MODULES, OWNER, PIN, ROOT, pinned_files

SOURCE = re.compile(r'git\+' + re.escape(OWNER) + r'/(wega-[a-z-]+)\?tag=([^#]+)#([0-9a-f]{40})')


def problems(root=ROOT):
    found, seen = [], {}
    for path in pinned_files(root):
        for match in PIN.finditer(path.read_text(encoding='utf-8')):
            seen.setdefault(match[2], {}).setdefault(match[3], set()).add(path.relative_to(root).as_posix())
    commits = {}
    for name in ('Cargo.lock', 'engines/Cargo.lock'):
        for package in tomllib.loads((root / name).read_text(encoding='utf-8'))['package']:
            source = package.get('source', '')
            match = SOURCE.fullmatch(source)
            if match:
                seen.setdefault(match[1], {}).setdefault(match[2], set()).add(f'{name} ({package["name"]})')
                commits.setdefault(match[1], set()).add(match[3])
            elif source.startswith(f'git+{OWNER}/'):
                found.append(f'{name}: {package["name"]} is not pinned to a tag: {source}')
    for module in sorted(seen.keys() | set(MODULES)):
        tags = seen.get(module, {})
        if module not in MODULES:
            found.append(f'{module}: not a known module')
        elif not tags:
            found.append(f'{module}: not pinned; is scripts/local-modules.py still on?')
        elif len(tags) > 1:
            found.append(f'{module}: several tags in use: ' + '; '.join(
                f'{tag} in {", ".join(sorted(where)[:3])}' for tag, where in sorted(tags.items())))
        elif len(commits.get(module, ())) != 1:
            found.append(f'{module}: lockfiles name {len(commits.get(module, ()))} commits for one tag')
    return found, {module: next(iter(tags)) for module, tags in seen.items()}


def main():
    found, tags = problems()
    for problem in found:
        print(problem, file=sys.stderr)
    if not found:
        print('Modules: ' + ', '.join(f'{module} {tags[module]}' for module in MODULES))
    return 1 if found else 0


if __name__ == '__main__':
    sys.exit(main())
