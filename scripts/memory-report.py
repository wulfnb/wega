#!/usr/bin/env python3
"""Compare the memory of a browser-bench.py run with recent runs on the same system.

    python3 scripts/memory-report.py results.json history.json

`history.json` holds the last runs and gets this one added. Memory over the limit is a warning;
with --fail it is an error. Load times and CPU use vary too much between machines to compare.
"""
import argparse
import json
from pathlib import Path
import statistics

KEPT = 10
LIMIT_PERCENT = 10


def medians(report):
    """Number of tabs -> median idle memory in MiB."""
    values = {}
    for run in report['resources']:
        if run['status'] == 'measured' and not run.get('reference'):
            values.setdefault(str(run['tabs']), []).append(run['idle_median_tree_rss_bytes'] / 1048576)
    return {tabs: round(statistics.median(v), 1) for tabs, v in values.items()}


def compare(now, history):
    """Rows (tabs, MiB now, median MiB of the history or None, percent or None)."""
    rows = []
    for tabs, value in sorted(now.items(), key=lambda item: int(item[0])):
        before = [run['memory'][tabs] for run in history if tabs in run['memory']]
        usual = statistics.median(before) if before else None
        rows.append((tabs, value, usual, 100 * (value / usual - 1) if usual else None))
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('results', type=Path)
    parser.add_argument('history', type=Path)
    parser.add_argument('--fail', action='store_true', help='fail when memory is over the limit')
    args = parser.parse_args()
    report = json.loads(args.results.read_text(encoding='utf-8'))
    history = json.loads(args.history.read_text(encoding='utf-8')) if args.history.is_file() else []
    now = medians(report)
    if not now:
        raise SystemExit('The report has no memory measurements')
    print(f'### Memory, compared with the last {len(history)} runs\n')
    print('| Tabs | Now (MiB) | Usual (MiB) | Change |\n| --- | --- | --- | --- |')
    over = []
    for tabs, value, usual, percent in compare(now, history):
        change = 'first run' if percent is None else f'{percent:+.1f}%'
        print(f"| {tabs} | {value:.1f} | {'' if usual is None else f'{usual:.1f}'} | {change} |")
        if percent is not None and percent > LIMIT_PERCENT:
            over.append(f'Memory with {tabs} tab(s) is {percent:.1f}% above the usual {usual:.1f} MiB')
    history.append({'commit': report.get('source_commit'), 'memory': now})
    args.history.parent.mkdir(parents=True, exist_ok=True)
    args.history.write_text(json.dumps(history[-KEPT:], indent=2) + '\n', encoding='utf-8')
    for message in over:
        print(f"::{'error' if args.fail else 'warning'}::{message}")
    return int(args.fail and bool(over))


if __name__ == '__main__':
    raise SystemExit(main())
