#!/usr/bin/env python3
"""Build Wega against module repositories checked out on this computer.

  on [MODULE...]   use the checkouts beside this repository (default: every one found)
  off              return to the pinned tags
  status           show what is in use

A named module may ask for newer tags of the modules it uses than this repository pins, as it
does between its release and ours. Those are downloaded to target/modules and used as well, so
that only one version of each is built.

"on" writes the untracked .cargo/modules.toml, which .cargo/config.toml includes, and
both commands refresh the two lockfiles. Do not commit the lockfiles while it is on;
scripts/check-module-versions.py rejects them.
"""
import argparse
import subprocess
import sys

from wega_modules import MODULES, OWNER, PIN, ROOT, WORKSPACES, packages, pinned_files, pins

CONFIG = ROOT / '.cargo/modules.toml'


def configuration(directories):
    """Cargo patches for {module: checkout directory}."""
    lines = ['# Written by scripts/local-modules.py; remove with "scripts/local-modules.py off".']
    forks = []
    for module, directory in directories.items():
        lines.append(f'\n[patch."{OWNER}/{module}"]')
        for name, path in sorted(packages(directory).items()):
            entry = f"{name} = {{ path = '{path.as_posix()}' }}"
            if 'vendor' in path.relative_to(directory).parts:
                forks.append(entry)
            elif name.startswith('wega-'):
                lines.append(entry)
    if forks:
        lines += ['\n[patch.crates-io]', *forks]
    return '\n'.join(lines) + '\n'


def newer_dependencies(directories, pinned):
    """{module: tag} that the checkouts ask for and that differ from what is pinned here."""
    return {module: tag for directory in directories.values() for module, tag in pins(directory).items()
            if module not in directories and pinned.get(module) != tag}


def download(module, tag):
    directory = ROOT / 'target/modules' / f'{module}-{tag}'
    if not directory.exists():
        directory.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(['git', '-c', 'advice.detachedHead=false', 'clone', '--quiet', '--depth', '1', '--branch', tag,
                        f'{OWNER}/{module}', str(directory)], check=True)
    return directory


def refresh():
    for manifest in WORKSPACES:
        # --quiet: each workspace uses only some modules, and Cargo warns about the others.
        subprocess.run(['cargo', 'metadata', '--quiet', '--format-version', '1', '--manifest-path', str(ROOT / manifest)],
                       cwd=ROOT, check=True, stdout=subprocess.DEVNULL)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('command', choices=('on', 'off', 'status'))
    parser.add_argument('modules', nargs='*', metavar='MODULE')
    args = parser.parse_args(argv)
    if args.command == 'status':
        print(CONFIG.read_text() if CONFIG.exists() else 'Using the pinned module tags.')
        return 0
    if args.command == 'off':
        CONFIG.unlink(missing_ok=True)
        refresh()
        print('Using the pinned module tags.')
        return 0
    unknown = set(args.modules) - set(MODULES)
    if unknown:
        parser.error(f'unknown module: {", ".join(sorted(unknown))}')
    wanted = args.modules or [module for module in MODULES if (ROOT.parent / module / '.git').exists()]
    missing = [module for module in wanted if not (ROOT.parent / module / '.git').exists()]
    if missing or not wanted:
        parser.error(f'not checked out in {ROOT.parent}: {", ".join(missing or MODULES)}')
    directories = {module: ROOT.parent / module for module in wanted}
    pinned = {module: tag for path in pinned_files() for _, module, tag, _ in PIN.findall(path.read_text(encoding='utf-8'))}
    newer = newer_dependencies(directories, pinned)
    directories |= {module: download(module, tag) for module, tag in newer.items()}
    CONFIG.write_text(configuration(directories), encoding='utf-8')
    refresh()
    print('Using local checkouts: ' + ', '.join(wanted))
    if newer:
        print('With the tags they ask for: ' + ', '.join(f'{module} {tag}' for module, tag in newer.items()))
    return 0


if __name__ == '__main__':
    sys.exit(main())
