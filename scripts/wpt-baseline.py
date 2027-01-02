#!/usr/bin/env python3
"""Write the list of expected passes of the web platform tests from several runs.

    python3 scripts/wpt-baseline.py run-1/results.json run-2/results.json

Only tests that pass in every run are listed. Use results made on GitHub's runner: fonts differ
between computers. Prints the tests that the old list names and the new one does not.
"""
import argparse
import json
from pathlib import Path

RUNNER = Path(__file__).resolve().parents[1] / 'engines/tests/compatibility/wpt-runner'


def baseline(runs, suites, commit):
    """The new baseline from `runs`, each a map from test to result."""
    if any(run.keys() != runs[0].keys() for run in runs):
        raise SystemExit('The runs did not cover the same tests')
    passing = sorted(url for url in runs[0] if all(run[url]['status'] == 'PASS' for run in runs))
    tallies = {suite: {'tests': 0, 'passing': 0, 'subtests': 0, 'subtests_passing': 0} for suite in suites}
    for url, result in runs[0].items():
        suite = max((s for s in suites if url.startswith(s + '/')), key=len, default=None)
        if suite is None:
            raise SystemExit(f'No suite for {url}')
        tally = tallies[suite]
        tally['tests'] += 1
        tally['passing'] += all(run[url]['status'] == 'PASS' for run in runs)
        tally['subtests'] += result.get('total', 1)
        tally['subtests_passing'] += min(run[url].get('passed', 0) for run in runs)
    return {'wpt_commit': commit, 'suites': tallies, 'passing': passing}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('results', nargs='+', type=Path)
    parser.add_argument('--baseline', type=Path, default=RUNNER / 'baseline.json')
    args = parser.parse_args()
    if len(args.results) < 2:
        parser.error('Give at least two runs: one cannot show which results change')
    runs = [json.loads(path.read_text(encoding='utf-8')) for path in args.results]
    old = json.loads(args.baseline.read_text(encoding='utf-8'))
    new = baseline(runs, list(old['suites']), (RUNNER / 'WPT_COMMIT').read_text().strip())
    changing = sum(len({run[url]['status'] for run in runs}) > 1 for url in runs[0])
    args.baseline.write_text(json.dumps(new, indent=2) + '\n', encoding='utf-8')
    lost = sorted(set(old['passing']) - set(new['passing']))
    for url in lost:
        print(f"{url}: {' '.join(run[url]['status'] if url in run else 'NOT RUN' for run in runs)}")
    print(f"{len(new['passing'])} tests listed, {len(old['passing'])} before; "
          f"{len(lost)} no longer; {changing} left out because their result changed")


if __name__ == '__main__':
    main()
