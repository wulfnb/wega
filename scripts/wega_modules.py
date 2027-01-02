"""The module repositories this repository joins, and where their sources are."""
import json
from pathlib import Path
import re
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]
OWNER = 'https://github.com/wulfnb'
# Each module lists the modules it depends on, so this is also the release order.
MODULES = {
    'wega-foundation': (),
    'wega-dom': (),
    'wega-css': ('wega-dom',),
    'wega-layout': ('wega-dom', 'wega-css'),
    'wega-js': ('wega-foundation',),
}
WORKSPACES = ('Cargo.toml', 'engines/Cargo.toml')
# Where a path under engines/ went when the repository was divided.
MOVED = (
    (('platform', 'protocol', 'network', 'services', 'diagnostics'), 'wega-foundation'),
    (('dom', 'html'), 'wega-dom'),
    (('css',), 'wega-css'),
    (('layout', 'graphics', 'vendor/blitz/anyrender_skia', 'vendor/blitz/skia-bindings'), 'wega-layout'),
    (('adapters/v8', 'vendor/deno', 'v8-spike'), 'wega-js'),
)
# A manifest names a module on one line; the recorded Blitz patch uses two, each after "+".
PIN = re.compile(r'(git = "' + re.escape(OWNER) + r'/(wega-[a-z-]+)"(?:, |\n\+?)tag = ")([^"]+)(")')


def pinned_files(root=ROOT):
    """Tracked files that pin a module tag."""
    found = []
    for path in [root / 'Cargo.toml', *sorted((root / 'engines').rglob('Cargo.toml')),
                 *sorted((root / 'engines/vendor/blitz/patches').glob('*.patch'))]:
        if 'target' not in path.relative_to(root).parts and PIN.search(path.read_text(encoding='utf-8')):
            found.append(path)
    return found


def locate(relative, root=ROOT):
    """The editable file for a path that may have moved to a module checked out beside `root`."""
    path = root / relative
    if path.exists():
        return path
    for prefixes, module in MOVED:
        for prefix in prefixes:
            if relative.startswith(f'engines/{prefix}/'):
                moved = root.parent / module / relative.removeprefix('engines/')
                if moved.exists() and (root / '.cargo/modules.toml').exists():
                    return moved
                raise FileNotFoundError(f'{relative} moved to {module}: check it out beside this repository '
                                        'and run scripts/local-modules.py on')
    raise FileNotFoundError(relative)


def package_directory(name, root=ROOT):
    """Directory of one package in the engine dependency graph, wherever Cargo put it."""
    graph = json.loads(subprocess.check_output(
        ['cargo', 'metadata', '--locked', '--format-version', '1', '--manifest-path', str(root / 'engines/Cargo.toml')],
        text=True, encoding='utf-8'))
    found = {Path(package['manifest_path']).parent for package in graph['packages'] if package['name'] == name}
    if len(found) != 1:
        raise RuntimeError(f'Expected one {name} package, found {sorted(map(str, found))}')
    return found.pop()


def packages(module_directory):
    """Package name -> directory for every crate and fork in a module checkout.

    `fuzz` is a workspace of its own that nothing depends on."""
    found = {}
    listed = subprocess.check_output(['git', '-C', str(module_directory), 'ls-files', '*Cargo.toml'], text=True)
    for line in listed.splitlines():
        if line.startswith('fuzz/'):
            continue
        package = tomllib.loads((module_directory / line).read_text(encoding='utf-8')).get('package')
        if package:
            found[package['name']] = (module_directory / line).parent
    return found


def pins(module_directory):
    """Module -> tag that a module checkout asks for in its own manifests."""
    found = {}
    listed = subprocess.check_output(['git', '-C', str(module_directory), 'ls-files', '*Cargo.toml'], text=True)
    for line in listed.splitlines():
        if not line.startswith('fuzz/'):
            for _, module, tag, _ in PIN.findall((module_directory / line).read_text(encoding='utf-8')):
                found[module] = tag
    return found
