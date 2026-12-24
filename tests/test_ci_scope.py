"""Pull-request scoping may skip work, but never a check a change can break."""
import contextlib
import importlib.util
import io
import json
from pathlib import Path
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location('ci_scope', ROOT / 'scripts/ci-scope.py')
scope = importlib.util.module_from_spec(spec)
spec.loader.exec_module(scope)

ALL = set(scope.JOBS)


def pr(*paths):
    return scope.select(paths, 'pull_request')


class SelectTests(unittest.TestCase):
    def test_every_non_pull_request_event_runs_everything(self):
        for event in ('push', 'workflow_dispatch', 'merge_group', 'schedule', ''):
            self.assertEqual(scope.select(['docs/a.md'], event), ALL)

    def test_documentation_and_spike_changes_select_nothing(self):
        self.assertEqual(pr('README.md', 'docs/step-08.md', 'docs/validation/x.md'), set())
        self.assertEqual(pr('engines/v8-spike/src/main.rs', '.github/workflows/v8-engine.yml'), set())

    def test_engine_changes_run_engine_and_desktop_suites_only(self):
        expected = {'lint', 'engine-validation', 'desktop-macos', 'desktop-windows'}
        self.assertEqual(pr('engines/wega/src/lib.rs'), expected)
        self.assertEqual(pr('engines/Cargo.lock'), expected)
        self.assertEqual(pr('scripts/build-wega-engine.py'), expected)
        self.assertEqual(pr('.github/workflows/standalone-engine-validation.yml'), {'lint', 'engine-validation'})

    def test_collector_and_site_changes_stay_local(self):
        self.assertEqual(pr('error-collector/src/main.rs'), {'lint', 'error-collector'})
        self.assertEqual(pr('site/index.html'), {'lint'})

    def test_app_changes_skip_only_engine_and_collector(self):
        for path in ('src/main.rs', 'vendor/servo-script-bindings/mem.rs', 'assets/icons/a.png', 'tests/test_auth.py', 'build.rs'):
            self.assertEqual(pr(path), ALL - {'engine-validation', 'error-collector'}, path)

    def test_docker_changes_run_the_linux_integration(self):
        expected = {'lint', 'linux-binaries', 'docker-integration'}
        for path in ('Dockerfile', 'docker/viewer/app.js', 'compose.quality.yaml', 'compose.yaml'):
            self.assertEqual(pr(path), expected, path)

    def test_shared_and_unknown_paths_fail_safe_to_everything(self):
        for path in ('Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', '.cargo/audit.toml', '.github/workflows/ci.yml',
                     'scripts/coverage.sh', 'packaging/windows/wega.iss', 'engines-new/x.rs', 'docs/diagram.svg'):
            self.assertEqual(pr(path), ALL, path)

    def test_mixed_changes_take_the_union(self):
        self.assertEqual(pr('error-collector/a.rs', 'engines/wega/a.rs'),
                         {'lint', 'error-collector', 'engine-validation', 'desktop-macos', 'desktop-windows'})

    def test_outputs_name_every_job_and_full(self):
        lines = scope.outputs({'lint'})
        self.assertIn('lint=true', lines)
        self.assertIn('core-matrix=false', lines)
        self.assertIn('full=false', lines)
        self.assertIn('full=true', scope.outputs(ALL))
        self.assertEqual(len(lines), len(scope.JOBS) + 1)


def needs(selected, results, scope_result='success'):
    value = {'changes': {'result': scope_result, 'outputs': {job: str(job in selected).lower() for job in scope.JOBS}}}
    value.update({job: {'result': results.get(job, 'skipped')} for job in scope.JOBS})
    return value


class GateTests(unittest.TestCase):
    def test_selected_jobs_must_succeed(self):
        self.assertEqual(scope.gate(needs({'lint'}, {'lint': 'success'})), [])
        self.assertEqual(len(scope.gate(needs({'lint'}, {'lint': 'failure'}))), 1)

    def test_a_selected_job_may_not_be_skipped(self):
        # A skip caused by a failed or cancelled dependency is still a failure.
        failures = scope.gate(needs({'lint', 'error-collector'}, {'lint': 'success'}))
        self.assertEqual(len(failures), 1)
        self.assertIn('error-collector: skipped', failures[0])

    def test_unselected_jobs_may_be_skipped_but_not_fail(self):
        self.assertEqual(scope.gate(needs(set(), {})), [])
        self.assertEqual(len(scope.gate(needs(set(), {'core-matrix': 'cancelled'}))), 1)

    def test_failed_scope_selection_fails_the_gate(self):
        self.assertEqual(scope.gate(needs(ALL, {}, scope_result='failure')), ['changes: failure'])
        self.assertEqual(scope.gate({}), ['changes: None'])


def leg(name, conclusion='success', labels=('ubuntu-24.04',), steps=1, runner='GitHub Actions 1', status='completed'):
    return {'name': name, 'status': status, 'conclusion': conclusion, 'labels': list(labels),
            'steps': [{}] * steps, 'runner_name': runner}


def no_runner(name, labels=('macos-15',)):
    return leg(name, 'cancelled', labels, steps=0, runner='')


ENGINE = 'Required engine validation / Native ('
DESKTOP = 'Desktop Native & Engine Suite (macOS)'


class MissingRunnerTests(unittest.TestCase):
    def setUp(self):
        # Printed for real, these would become warnings on the CI run itself.
        output = contextlib.redirect_stdout(io.StringIO())
        output.__enter__()
        self.addCleanup(output.__exit__, None, None, None)

    def gate(self, job, jobs, result='abandoned'):
        return scope.gate(needs({job}, {job: result}), lambda: jobs)

    def test_a_macos_job_without_a_runner_only_warns(self):
        self.assertEqual(self.gate('desktop-macos', [no_runner(DESKTOP)]), [])
        self.assertEqual(self.gate('engine-validation', [leg(ENGINE + 'ubuntu)'), no_runner(ENGINE + 'macos)')]), [])

    def test_other_legs_must_still_pass(self):
        for other in (leg(ENGINE + 'ubuntu)', 'failure'), leg(ENGINE + 'ubuntu)', 'cancelled'),
                      no_runner(ENGINE + 'windows)', ['windows-2022'])):
            self.assertEqual(len(self.gate('engine-validation', [other, no_runner(ENGINE + 'macos)')])), 1)

    def test_a_macos_job_that_started_must_pass(self):
        for conclusion in ('failure', 'cancelled', 'timed_out'):
            self.assertEqual(len(self.gate('desktop-macos', [leg(DESKTOP, conclusion, ['macos-15'])])), 1)

    def test_cancelled_runs_and_other_platforms_fail_without_a_lookup(self):
        def fetch():
            raise AssertionError('no lookup expected')
        self.assertEqual(len(scope.gate(needs({'desktop-macos'}, {'desktop-macos': 'cancelled'}), fetch)), 1)
        self.assertEqual(len(scope.gate(needs({'desktop-windows'}, {'desktop-windows': 'abandoned'}), fetch)), 1)

    def test_unfinished_or_unknown_jobs_fail(self):
        waits = []
        for jobs in ([], [leg(DESKTOP, None, status='in_progress')]):
            self.assertFalse(scope.only_runner_missing(DESKTOP, lambda: jobs, waits.append))
        self.assertEqual(len(waits), 10)

    def test_check_requires_every_need(self):
        legs = {'build': 'Package ('}
        jobs = [leg('Package (Intel)'), no_runner('Package (Apple)')]
        value = {'build': {'result': 'abandoned'}, 'linux': {'result': 'success'}}
        self.assertEqual(scope.check(value, legs, lambda: jobs), [])
        value['linux']['result'] = 'skipped'
        self.assertEqual(scope.check(value, legs, lambda: jobs), ['linux: skipped'])

    def test_run_jobs_refuses_an_incomplete_page(self):
        env = {'GITHUB_REPOSITORY': 'o/r', 'GITHUB_RUN_ID': '1'}
        for total, ok in ((1, True), (2, False)):
            with mock.patch.object(scope.subprocess, 'check_output', return_value=json.dumps({'total_count': total, 'jobs': [{}]})):
                if ok:
                    self.assertEqual(scope.run_jobs(env), [{}])
                else:
                    self.assertRaises(RuntimeError, scope.run_jobs, env)


class CommandTests(unittest.TestCase):
    def test_check_exit_code_follows_failures(self):
        for result, expected in (('success', 0), ('failure', 1)):
            code = scope.main(['check', '--macos', 'a=A ('], {'NEEDS': json.dumps({'a': {'result': result}})},
                              io.StringIO(), io.StringIO())
            self.assertEqual(code, expected)

    def test_select_reads_paths_and_writes_outputs(self):
        stdout = io.StringIO()
        code = scope.main(['select'], {'GITHUB_EVENT_NAME': 'pull_request'}, io.StringIO('site/a.js\n\n'), stdout)
        self.assertEqual(code, 0)
        self.assertIn('lint=true', stdout.getvalue().splitlines())
        self.assertIn('full=false', stdout.getvalue().splitlines())

    def test_gate_exit_code_follows_failures(self):
        for results, expected in (({'lint': 'success'}, 0), ({'lint': 'failure'}, 1)):
            stdout = io.StringIO()
            code = scope.main(['gate'], {'NEEDS': json.dumps(needs({'lint'}, results))}, io.StringIO(), stdout)
            self.assertEqual(code, expected)
            self.assertIn('CI gate:', stdout.getvalue())


if __name__ == '__main__':
    unittest.main()
