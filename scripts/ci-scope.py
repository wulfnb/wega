#!/usr/bin/env python3
"""Select the CI jobs a pull request needs, and gate on exactly those.

Only pull requests are scoped. Every push, merge-queue, tag and CD invocation
runs the complete suite, so a release never depends on this mapping. A path no
rule recognises selects everything: an unknown file can only cost time, never
skip a check that should have run.

GitHub drops a job when no hosted runner picks it up (about 15 minutes) and reports
it as `abandoned`. For macOS, whose runners are scarce, the gates accept that with a
warning. Anything that started and did not succeed still fails.
"""
import argparse
import json
import os
import re
import subprocess
import sys
import time

JOBS = (
    'lint',
    'engine-validation',
    'error-collector',
    'core-matrix',
    'desktop-macos',
    'desktop-windows',
    'linux-binaries',
    'docker-integration',
)

DESKTOP = ('desktop-macos', 'desktop-windows')
LINUX = ('linux-binaries', 'docker-integration')

# First match wins. Lint always accompanies product jobs because they need it.
RULES = (
    # Markdown documentation, and the V8 spike that v8-engine.yml validates on its own.
    (r'^(docs/.*|[^/]+)\.md$', ()),
    (r'^engines/v8-spike/', ()),
    (r'^\.github/workflows/v8-engine\.yml$', ()),
    # The website's scripts are measured by the JavaScript coverage in lint.
    (r'^site/', ('lint',)),
    (r'^error-collector/', ('lint', 'error-collector')),
    # The desktop app bundles wega-engine and links engines/platform and
    # engines/network; both desktop suites run the packaged engine.
    (r'^engines/', ('lint', 'engine-validation') + DESKTOP),
    (r'^scripts/(build-wega-engine|v8_prebuilt|verify-engine-vendor)\.py$', ('lint', 'engine-validation') + DESKTOP),
    (r'^\.github/workflows/standalone-engine-validation\.yml$', ('lint', 'engine-validation')),
    (r'^(src|vendor|assets|tests)/', ('lint', 'core-matrix') + DESKTOP + LINUX),
    (r'^build\.rs$', ('lint', 'core-matrix') + DESKTOP + LINUX),
    (r'^(Dockerfile|docker/|compose[^/]*\.ya?ml$)', ('lint',) + LINUX),
)


def jobs_for(path):
    for pattern, jobs in RULES:
        if re.search(pattern, path):
            return set(jobs)
    return set(JOBS)


def select(paths, event):
    if event != 'pull_request':
        return set(JOBS)
    selected = set()
    for path in paths:
        selected |= jobs_for(path)
    return selected


def outputs(selected):
    lines = [f"{job}={str(job in selected).lower()}" for job in JOBS]
    lines.append(f"full={str(selected == set(JOBS)).lower()}")
    return lines


# CI jobs with macOS legs, and the text their job names contain.
MACOS_LEGS = {
    'engine-validation': 'Required engine validation / ',
    'desktop-macos': 'Desktop Native & Engine Suite (macOS)',
}


def run_jobs(environ=os.environ):
    """The latest attempt of every job in this workflow run."""
    path = f"repos/{environ['GITHUB_REPOSITORY']}/actions/runs/{environ['GITHUB_RUN_ID']}/jobs?filter=latest&per_page=100"
    page = json.loads(subprocess.check_output(['gh', 'api', path], text=True))
    if page['total_count'] > len(page['jobs']):
        raise RuntimeError('More jobs than one page; refusing to judge an incomplete list')
    return page['jobs']


def never_started_macos(job):
    return (job['conclusion'] == 'cancelled' and not job['steps'] and not job['runner_name']
            and any(label.startswith('macos') for label in job['labels']))


def only_runner_missing(leg, fetch, wait=time.sleep):
    """True if every job matching `leg` passed or is a macOS job that got no runner."""
    for attempt in range(5):
        legs = [job for job in fetch() if leg in job['name']]
        if legs and all(job['status'] == 'completed' for job in legs):
            break
        wait(5)  # The jobs API can trail the results in `needs`.
    else:
        return False
    if not all(job['conclusion'] == 'success' or never_started_macos(job) for job in legs):
        return False
    for job in legs:
        if never_started_macos(job):
            print(f"::warning::Skipped, no macOS runner was available: {job['name']}")
    return True


def check(needs, legs, fetch=run_jobs):
    """Return failures among `needs`; `legs` names the jobs that may lack a macOS runner."""
    failures = []
    for job, value in needs.items():
        result = value.get('result')
        if result == 'success':
            continue
        if result == 'abandoned' and job in legs and only_runner_missing(legs[job], fetch):
            continue
        failures.append(f'{job}: {result}')
    return failures


def gate(needs, fetch=run_jobs):
    """Return failures: a job failed, or skipped although its scope selected it."""
    scope = needs.get('changes', {})
    if scope.get('result') != 'success':
        return [f"changes: {scope.get('result')}"]
    selected = scope.get('outputs', {})
    failures = []
    for job in JOBS:
        result = needs.get(job, {}).get('result')
        if result == 'success':
            continue
        if result == 'skipped' and selected.get(job) != 'true':
            continue
        if result == 'abandoned' and job in MACOS_LEGS and only_runner_missing(MACOS_LEGS[job], fetch):
            continue
        failures.append(f"{job}: {result} (selected={selected.get(job)})")
    return failures


def main(argv=None, environ=os.environ, stdin=sys.stdin, stdout=sys.stdout):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('command', choices=('select', 'gate', 'check'))
    parser.add_argument('--macos', action='append', default=[], metavar='JOB=NAME',
                        help='check: a needed job, and the job name to inspect if no macOS runner picked it up')
    args = parser.parse_args(argv)
    if args.command == 'select':
        paths = [line.strip() for line in stdin if line.strip()]
        selected = select(paths, environ.get('GITHUB_EVENT_NAME', ''))
        for line in outputs(selected):
            print(line, file=stdout)
        return 0
    needs = json.loads(environ['NEEDS'])
    if args.command == 'check':
        failures = check(needs, dict(item.split('=', 1) for item in args.macos))
    else:
        failures = gate(needs)
    for failure in failures:
        print(failure, file=stdout)
    print('CI gate: ' + ('FAILED' if failures else 'no selected check failed'), file=stdout)
    return 1 if failures else 0


if __name__ == '__main__':
    sys.exit(main())
