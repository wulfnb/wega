"""The memory report and the list of expected web platform tests."""
import importlib.util
from pathlib import Path
import unittest


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace('-', '_'), Path(__file__).resolve().parents[1] / f'scripts/{name}.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


memory = load('memory-report')
wpt = load('wpt-baseline')


class MemoryTests(unittest.TestCase):
    def test_median_per_tab_count_ignores_failed_and_reference_runs(self):
        def row(tabs, mib, **extra):
            return {'status': 'measured', 'tabs': tabs, 'idle_median_tree_rss_bytes': mib * 1048576, **extra}
        report = {'resources': [row(1, 200), row(1, 260), row(1, 220), row(5, 470),
                                row(1, 9000, reference=True), {'status': 'error', 'tabs': 5}]}
        self.assertEqual(memory.medians(report), {'1': 220.0, '5': 470.0})

    def test_change_is_measured_from_the_median_of_the_history(self):
        history = [{'memory': {'1': 200}}, {'memory': {'1': 900}}, {'memory': {'1': 210}}]
        rows = memory.compare({'5': 470, '1': 231}, history)
        self.assertEqual(rows[0][:3], ('1', 231, 210))
        self.assertAlmostEqual(rows[0][3], 10.0)
        self.assertEqual(rows[1], ('5', 470, None, None))


class BaselineTests(unittest.TestCase):
    def test_only_tests_that_pass_in_every_run_are_listed(self):
        first = {'css/a/1': {'status': 'PASS', 'passed': 3, 'total': 3}, 'css/a/2': {'status': 'PASS', 'passed': 1, 'total': 1},
                 'css/a-b/3': {'status': 'FAIL', 'passed': 1, 'total': 2}}
        second = {**first, 'css/a/2': {'status': 'TIMEOUT'}}
        new = wpt.baseline([first, second], ['css/a', 'css/a-b'], 'abc')
        self.assertEqual(new['passing'], ['css/a/1'])
        self.assertEqual(new['suites']['css/a'], {'tests': 2, 'passing': 1, 'subtests': 4, 'subtests_passing': 3})
        self.assertEqual(new['suites']['css/a-b'], {'tests': 1, 'passing': 0, 'subtests': 2, 'subtests_passing': 1})

    def test_runs_over_different_tests_are_refused(self):
        with self.assertRaises(SystemExit):
            wpt.baseline([{'css/a/1': {'status': 'PASS'}}, {}], ['css/a'], 'abc')


if __name__ == '__main__':
    unittest.main()
