"""The join must stay consistent: one tag per module, and edits only where intended."""
import importlib.util
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
import wega_modules  # noqa: E402


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace('-', '_'), ROOT / f'scripts/{name}.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


check, bump, local = load('check-module-versions'), load('bump-module'), load('local-modules')
COMMIT = 'a' * 40


def tree(root, app='v1.0.0', engine='v1.0.0', commit=COMMIT, source=None):
    """A minimal checkout that pins every module."""
    (root / 'engines').mkdir()
    for folder, tag in (('', app), ('engines', engine)):
        pins = ''.join(f'{module}-x = {{ git = "{wega_modules.OWNER}/{module}", tag = "{tag}" }}\n'
                       for module in wega_modules.MODULES)
        (root / folder / 'Cargo.toml').write_text('[dependencies]\n' + pins)
        (root / folder / 'Cargo.lock').write_text(''.join(
            f'[[package]]\nname = "{module}-x"\nversion = "0.1.0"\n'
            f'source = "{source or f"git+{wega_modules.OWNER}/{module}?tag={tag}#{commit if folder else COMMIT}"}"\n'
            for module in wega_modules.MODULES))


class VersionTests(unittest.TestCase):
    def check(self, **options):
        with tempfile.TemporaryDirectory() as directory:
            tree(Path(directory), **options)
            return check.problems(Path(directory))[0]

    def test_this_checkout_pins_every_module_once(self):
        self.assertEqual(check.problems()[0], [])

    def test_matching_pins_pass(self):
        self.assertEqual(self.check(), [])

    def test_the_app_and_worker_may_not_use_different_tags(self):
        found = self.check(engine='v1.0.1')
        self.assertEqual(len(found), len(wega_modules.MODULES))
        self.assertIn('several tags in use', found[0])

    def test_a_moved_tag_is_rejected(self):
        self.assertIn('2 commits for one tag', self.check(commit='b' * 40)[0])

    def test_an_untagged_source_is_rejected(self):
        found = self.check(source=f'git+{wega_modules.OWNER}/wega-css?branch=main#{COMMIT}')
        self.assertIn('not pinned to a tag', found[0])


class PinTests(unittest.TestCase):
    def test_bump_changes_only_the_named_module_in_manifests_and_patches(self):
        css, layout = (f'{wega_modules.OWNER}/wega-{name}' for name in ('css', 'layout'))
        manifest = f'a = {{ git = "{css}", tag = "v0.1.0" }}\nb = {{git = "{layout}", tag = "v0.1.0",optional=true}}\n'
        patch = f'+git = "{layout}"\n+tag = "v0.1.0"\n'
        self.assertEqual(bump.rewrite(manifest + patch, {'wega-layout': 'v0.2.0'}),
                         manifest.replace(f'{layout}", tag = "v0.1.0', f'{layout}", tag = "v0.2.0') + patch.replace('v0.1.0', 'v0.2.0'))

    def test_every_recorded_pin_is_found(self):
        found = {path.relative_to(ROOT).as_posix() for path in wega_modules.pinned_files()}
        self.assertLessEqual({'Cargo.toml', 'engines/Cargo.toml', 'engines/wega/Cargo.toml',
                              'engines/vendor/blitz/blitz-dom/Cargo.toml',
                              'engines/vendor/blitz/patches/wega-owned-images.patch'}, found)

    def test_moved_paths_need_a_local_checkout(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / 'wega'
            (root / '.cargo').mkdir(parents=True)
            source = Path(directory) / 'wega-css/css/parser/lib.rs'
            source.parent.mkdir(parents=True)
            source.write_text('')
            with self.assertRaisesRegex(FileNotFoundError, 'local-modules.py on'):
                wega_modules.locate('engines/css/parser/lib.rs', root)
            (root / '.cargo/modules.toml').write_text('')
            self.assertEqual(wega_modules.locate('engines/css/parser/lib.rs', root), source)
            with self.assertRaises(FileNotFoundError):
                wega_modules.locate('engines/wega/missing.rs', root)

    def test_local_configuration_covers_crates_and_forks(self):
        with tempfile.TemporaryDirectory() as directory:
            module = Path(directory)
            for folder, name in (('adapters/v8', 'wega-adapter-v8'), ('vendor/deno/deno_core', 'deno_core'), ('spike', 'v8-spike'), ('fuzz', 'wega-js-fuzz')):
                (module / folder).mkdir(parents=True)
                (module / folder / 'Cargo.toml').write_text(f'[package]\nname = "{name}"\n')
            subprocess.run(['git', 'init', '-q', directory], check=True)
            subprocess.run(['git', '-C', directory, 'add', '.'], check=True)
            text = local.configuration({'wega-js': module})
        crates, forks = text.split('[patch.crates-io]')
        self.assertIn('wega-adapter-v8 = ', crates)
        self.assertIn('deno_core = ', forks)
        self.assertNotIn('v8-spike', text)
        self.assertNotIn('fuzz', text)

    def test_a_module_brings_the_newer_tags_it_asks_for(self):
        with tempfile.TemporaryDirectory() as directory:
            module = Path(directory)
            (module / 'fuzz').mkdir()
            pin = lambda name, tag: f'{name}-x = {{ git = "{wega_modules.OWNER}/{name}", tag = "{tag}" }}\n'
            (module / 'Cargo.toml').write_text('[dependencies]\n' + pin('wega-dom', 'v1.0.1') + pin('wega-css', 'v1.0.0'))
            (module / 'fuzz/Cargo.toml').write_text('[dependencies]\n' + pin('wega-css', 'v0.9.0'))
            subprocess.run(['git', 'init', '-q', directory], check=True)
            subprocess.run(['git', '-C', directory, 'add', '.'], check=True)
            pinned = {'wega-dom': 'v1.0.0', 'wega-css': 'v1.0.0'}
            self.assertEqual(local.newer_dependencies({'wega-layout': module}, pinned), {'wega-dom': 'v1.0.1'})
            self.assertEqual(local.newer_dependencies({'wega-layout': module, 'wega-dom': module}, pinned), {})


if __name__ == '__main__':
    unittest.main()
