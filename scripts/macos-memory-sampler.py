#!/usr/bin/env python3
"""Sample one macOS process's memory and CPU metrics as JSON.

The sampler reads only numeric columns from ps and summary footprint lines
from vmmap. It does not open windows, inspect application content, or emit
raw command output.
"""
import argparse
from datetime import datetime, timezone
from decimal import Decimal, InvalidOperation, ROUND_HALF_UP
import json
import math
import os
from pathlib import Path
import platform
import re
import statistics
import subprocess
import sys
import tempfile
import time

PS_COMMAND = '/bin/ps'
VMMAP_COMMAND = '/usr/bin/vmmap'
COMMAND_TIMEOUT_SECONDS = 30.0
DEFAULT_SCENARIO = 'unspecified'
TOOL_ENV = {'LC_ALL': 'C', 'LANG': 'C', 'PATH': '/usr/bin:/bin'}
SIZE_MULTIPLIERS = {'': 1, 'B': 1}
for power, prefix in enumerate('KMGTPE', start=1):
    for suffix in ('', 'B', 'IB'):
        SIZE_MULTIPLIERS[prefix + suffix] = 1024**power
_MEMORY_VALUE = r'([0-9][0-9,]*(?:\.[0-9]+)?)[ \t]*([A-Za-z]*)'
_FOOTPRINT_PATTERN = re.compile(
    rf'^[ \t]*Physical footprint:[ \t]*{_MEMORY_VALUE}[ \t]*$',
    re.IGNORECASE | re.MULTILINE)
_PEAK_FOOTPRINT_PATTERN = re.compile(
    rf'^[ \t]*Physical footprint[ \t]*\(peak\)[ \t]*:[ \t]*'
    rf'{_MEMORY_VALUE}[ \t]*$', re.IGNORECASE | re.MULTILINE)


class SamplingError(RuntimeError):
    pass


def positive_integer(value):
    try:
        parsed = int(value)
    except ValueError as error:
        raise argparse.ArgumentTypeError(
            'must be a positive integer') from error
    if parsed <= 0:
        raise argparse.ArgumentTypeError('must be a positive integer')
    return parsed


def nonnegative_number(value):
    try:
        parsed = float(value)
    except ValueError as error:
        raise argparse.ArgumentTypeError(
            'must be a non-negative number') from error
    if not math.isfinite(parsed) or parsed < 0:
        raise argparse.ArgumentTypeError('must be a non-negative number')
    return parsed


def scenario_label(value):
    label = value.strip()
    if not label:
        raise argparse.ArgumentTypeError('must not be empty')
    return label


def utc_timestamp():
    return datetime.now(
        timezone.utc).isoformat(timespec='milliseconds').replace('+00:00', 'Z')


def parse_memory_bytes(value, unit):
    multiplier = SIZE_MULTIPLIERS.get(unit.upper())
    if multiplier is None:
        raise SamplingError('vmmap returned an unsupported size unit')
    try:
        numeric_value = Decimal(value.replace(',', ''))
    except InvalidOperation as error:
        raise SamplingError('vmmap returned an invalid size') from error
    byte_count = numeric_value * multiplier
    return int(byte_count.to_integral_value(rounding=ROUND_HALF_UP))


def parse_vmmap_summary(output):
    footprint_match = _FOOTPRINT_PATTERN.search(output)
    peak_match = _PEAK_FOOTPRINT_PATTERN.search(output)
    if footprint_match is None:
        raise SamplingError('vmmap output is missing the physical footprint')
    if peak_match is None:
        raise SamplingError(
            'vmmap output is missing the peak physical footprint')
    footprint_bytes = parse_memory_bytes(footprint_match.group(1),
                                         footprint_match.group(2))
    peak_bytes = parse_memory_bytes(peak_match.group(1), peak_match.group(2))
    return footprint_bytes, peak_bytes


def parse_ps_output(output):
    fields = output.split()
    if len(fields) != 2:
        raise SamplingError('ps returned unexpected output')
    try:
        rss_kib = int(fields[0])
        cpu_percent = float(fields[1])
    except ValueError as error:
        raise SamplingError('ps returned unexpected output') from error
    if rss_kib < 0 or not math.isfinite(cpu_percent) or cpu_percent < 0:
        raise SamplingError('ps returned unexpected output')
    return rss_kib * 1024, cpu_percent


def run_tool(argv, timeout=COMMAND_TIMEOUT_SECONDS):
    tool_name = argv[0].rsplit('/', 1)[-1]
    try:
        result = subprocess.run(argv,
                                check=False,
                                capture_output=True,
                                encoding='utf-8',
                                errors='replace',
                                env=TOOL_ENV,
                                stdin=subprocess.DEVNULL,
                                timeout=timeout)
    except subprocess.TimeoutExpired as error:
        raise SamplingError(f'{tool_name} timed out') from error
    except OSError as error:
        raise SamplingError(f'{tool_name} could not start') from error
    if result.returncode != 0:
        raise SamplingError(
            f'{tool_name} failed with exit status {result.returncode}')
    return result.stdout


def sample_once(pid, timeout=COMMAND_TIMEOUT_SECONDS):
    ps_output = run_tool(
        [PS_COMMAND, '-p', str(pid), '-o', 'rss=,%cpu='], timeout)
    rss_bytes, cpu_percent = parse_ps_output(ps_output)
    vmmap_output = run_tool([VMMAP_COMMAND, '-summary', str(pid)], timeout)
    footprint_bytes, peak_bytes = parse_vmmap_summary(vmmap_output)
    return {
        'timestamp': utc_timestamp(),
        'vmmap_footprint_bytes': footprint_bytes,
        'vmmap_peak_footprint_bytes': peak_bytes,
        'rss_bytes': rss_bytes,
        'cpu_percent': cpu_percent,
    }


def summarize_samples(samples):
    if not samples:
        return None
    return {
        'median_footprint_bytes':
            int(
                round(
                    statistics.median(
                        s['vmmap_footprint_bytes'] for s in samples))),
        'max_peak_footprint_bytes':
            max(s['vmmap_peak_footprint_bytes'] for s in samples),
        'median_rss_bytes':
            int(round(statistics.median(s['rss_bytes'] for s in samples))),
        'median_cpu_percent':
            round(statistics.median(s['cpu_percent'] for s in samples), 2),
    }


def evaluate_budget(summary, budget_data, scenario):
    scenarios = budget_data.get('scenarios', {})
    limits = scenarios.get(scenario)
    if limits is None:
        raise SamplingError(f'memory budget has no scenario named {scenario!r}')
    if summary is None:
        return {'passed': False, 'limits': limits, 'violations': ['no samples']}
    violations = []
    checks = [
        ('max_median_footprint_mib', 'median_footprint_bytes',
         'median physical footprint'),
        ('max_peak_footprint_mib', 'max_peak_footprint_bytes',
         'peak physical footprint'),
        ('max_median_rss_mib', 'median_rss_bytes', 'median RSS'),
    ]
    for limit_key, metric_key, label in checks:
        if limit_key not in limits:
            continue
        limit_bytes = int(round(float(limits[limit_key]) * 1024 * 1024))
        actual_bytes = summary[metric_key]
        if actual_bytes > limit_bytes:
            actual_mib = actual_bytes / (1024 * 1024)
            violations.append(
                f'{label} {actual_mib:.2f} MiB exceeds budget {limits[limit_key]} MiB'
            )
    return {
        'passed': not violations,
        'limits': limits,
        'violations': violations
    }


def resolve_app_executable(app_path):
    path = Path(app_path).resolve()
    if path.is_dir() and path.suffix == '.app':
        executable = path / 'Contents/MacOS/Anywhere'
        if executable.is_file():
            return executable
        raise SamplingError(f'app bundle is missing executable: {executable}')
    if path.is_file():
        return path
    raise SamplingError(f'executable not found: {path}')


def collect_isolated_app_report(app_path, count, interval, warmup, scenario):
    executable = resolve_app_executable(app_path)
    with tempfile.TemporaryDirectory(prefix='anywhere-memory-') as temp_dir:
        env = os.environ.copy()
        env['ANYWHERE_DATA_DIR'] = temp_dir
        process = subprocess.Popen(
            [str(executable)],
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        try:
            if warmup > 0:
                time.sleep(warmup)
            if process.poll() is not None:
                raise SamplingError(
                    f'app exited early with status {process.returncode}')
            return collect_report(process.pid, count, interval, scenario)
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5.0)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=5.0)


def collect_report(pid, count, interval, scenario):
    report = {
        'schema_version': 1,
        'pid': pid,
        'scenario': scenario,
        'requested_samples': count,
        'interval_seconds': interval,
        'complete': False,
        'samples': [],
    }
    try:
        next_sample_start = time.monotonic()
        for index in range(count):
            if index > 0:
                remaining = next_sample_start - time.monotonic()
                if remaining > 0:
                    time.sleep(remaining)
            sample_started = time.monotonic()
            sample = {'index': index}
            sample.update(sample_once(pid))
            report['samples'].append(sample)
            next_sample_start = sample_started + interval
    except SamplingError as error:
        report['error'] = str(error)
    else:
        report['complete'] = True
    summary = summarize_samples(report['samples'])
    if summary is not None:
        report['summary'] = summary
    return report


def build_parser():
    parser = argparse.ArgumentParser(description=__doc__)
    target = parser.add_mutually_exclusive_group(required=True)
    target.add_argument('--pid',
                        type=positive_integer,
                        help='target process ID')
    target.add_argument('--launch-app',
                        type=Path,
                        help='launch an isolated Anywhere.app or executable')
    parser.add_argument('--count',
                        default=1,
                        type=positive_integer,
                        help='number of samples to collect (default: 1)')
    parser.add_argument('--interval',
                        default=1.0,
                        type=nonnegative_number,
                        help='seconds between samples (default: 1)')
    parser.add_argument('--warmup',
                        default=2.0,
                        type=nonnegative_number,
                        help='seconds to wait after --launch-app (default: 2)')
    parser.add_argument('--scenario',
                        default=DEFAULT_SCENARIO,
                        type=scenario_label,
                        help='label recorded with the sample set')
    parser.add_argument(
        '--budget',
        type=Path,
        help='JSON budget file to enforce against summary metrics')
    parser.add_argument('--output',
                        type=Path,
                        help='optional file path to also write the JSON report')
    return parser


def main(argv=None):
    parser = build_parser()
    options = parser.parse_args(argv)
    if platform.system() != 'Darwin':
        parser.error('this sampler requires macOS')
    try:
        if options.launch_app is not None:
            report = collect_isolated_app_report(options.launch_app,
                                                 options.count,
                                                 options.interval,
                                                 options.warmup,
                                                 options.scenario)
        else:
            report = collect_report(options.pid, options.count,
                                    options.interval, options.scenario)
        budget_passed = True
        if options.budget is not None:
            budget_data = json.loads(options.budget.read_text(encoding='utf-8'))
            budget_result = evaluate_budget(report.get('summary'), budget_data,
                                            options.scenario)
            report['budget'] = budget_result
            budget_passed = budget_result['passed']
    except (OSError, ValueError, SamplingError) as error:
        report = {
            'schema_version': 1,
            'scenario': options.scenario,
            'complete': False,
            'samples': [],
            'error': str(error),
        }
        budget_passed = False
    rendered = json.dumps(report, ensure_ascii=False, indent=2) + '\n'
    if options.output is not None:
        options.output.parent.mkdir(parents=True, exist_ok=True)
        options.output.write_text(rendered, encoding='utf-8')
    sys.stdout.write(rendered)
    return 0 if (report['complete'] and budget_passed) else 1


if __name__ == '__main__':
    raise SystemExit(main())
