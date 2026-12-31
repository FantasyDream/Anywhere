import contextlib
import importlib.util
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location(
    'macos_memory_sampler',
    Path(__file__).resolve().parents[1] / 'macos-memory-sampler.py')
sampler = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sampler)


class MacosMemorySamplerTests(unittest.TestCase):

    def test_vmmap_summary_parses_only_footprint_lines(self):
        output = """\
Process: sample-process [999]
Path: /private/example/ignored-content
Physical footprint:         96.5M
Physical footprint (peak):  1.25G
Other ignored output
"""
        self.assertEqual(
            sampler.parse_vmmap_summary(output),
            (101187584, 1342177280),
        )

    def test_vmmap_summary_accepts_binary_units_and_rejects_bad_values(self):
        output = """\
Physical footprint: 512K
Physical footprint (peak): 2.0GB
"""
        self.assertEqual(
            sampler.parse_vmmap_summary(output),
            (524288, 2147483648),
        )
        with self.assertRaisesRegex(sampler.SamplingError, 'peak'):
            sampler.parse_vmmap_summary('Physical footprint: 1M\n')
        with self.assertRaisesRegex(sampler.SamplingError, 'size unit'):
            sampler.parse_vmmap_summary('Physical footprint: 1XB\n'
                                        'Physical footprint (peak): 2M\n')

    def test_ps_numeric_columns_convert_rss_to_bytes(self):
        self.assertEqual(
            sampler.parse_ps_output('  12345  12.5\n'),
            (12641280, 12.5),
        )
        for value in ['', '12345', '12345 nope', '-1 2.0', '1 nan']:
            with self.subTest(value=value):
                with self.assertRaisesRegex(sampler.SamplingError, 'ps'):
                    sampler.parse_ps_output(value)

    def test_sample_once_calls_only_read_only_macos_tools(self):
        calls = []

        def fake_run_tool(argv, timeout):
            calls.append((argv, timeout))
            if argv[0] == sampler.PS_COMMAND:
                return ' 2048 1.5\n'
            return ('Process: private-name\n'
                    'Physical footprint: 10M\n'
                    'Physical footprint (peak): 11M\n')

        with patch.object(sampler, 'run_tool', side_effect=fake_run_tool), \
                patch.object(sampler, 'utc_timestamp',
                             return_value='2026-12-30T00:00:00.000Z'):
            sample = sampler.sample_once(321)
        self.assertEqual(
            calls,
            [
                ([sampler.PS_COMMAND, '-p', '321', '-o', 'rss=,%cpu='
                 ], sampler.COMMAND_TIMEOUT_SECONDS),
                ([sampler.VMMAP_COMMAND, '-summary', '321'
                 ], sampler.COMMAND_TIMEOUT_SECONDS),
            ],
        )
        self.assertEqual(
            sample,
            {
                'timestamp': '2026-12-30T00:00:00.000Z',
                'vmmap_footprint_bytes': 10485760,
                'vmmap_peak_footprint_bytes': 11534336,
                'rss_bytes': 2097152,
                'cpu_percent': 1.5,
            },
        )

    def test_tool_runner_disables_input_and_does_not_leak_raw_output(self):
        completed = subprocess.CompletedProcess(
            ['/bin/ps'],
            returncode=0,
            stdout=' 10 0.5\n',
            stderr='ignored stderr',
        )
        with patch.object(sampler.subprocess, 'run',
                          return_value=completed) as run:
            output = sampler.run_tool(['/bin/ps', '-p', '1'])
        self.assertEqual(output, ' 10 0.5\n')
        run.assert_called_once_with(
            ['/bin/ps', '-p', '1'],
            check=False,
            capture_output=True,
            encoding='utf-8',
            errors='replace',
            env=sampler.TOOL_ENV,
            stdin=subprocess.DEVNULL,
            timeout=sampler.COMMAND_TIMEOUT_SECONDS,
        )

        failed = subprocess.CompletedProcess(
            ['/bin/ps'],
            returncode=1,
            stdout='private stdout',
            stderr='private stderr',
        )
        with patch.object(sampler.subprocess, 'run', return_value=failed):
            with self.assertRaisesRegex(
                    sampler.SamplingError,
                    '^ps failed with exit status 1$') as caught:
                sampler.run_tool(['/bin/ps'])
        self.assertNotIn('private', str(caught.exception))

    def test_cli_emits_json_for_count_interval_and_scenario(self):
        samples = [{
            'timestamp': f'2026-12-30T00:00:0{index}.000Z',
            'vmmap_footprint_bytes': 1000 + index,
            'vmmap_peak_footprint_bytes': 2000 + index,
            'rss_bytes': 3000 + index,
            'cpu_percent': 0.5 * index,
        } for index in range(3)]
        stdout = io.StringIO()
        current_time = [0.0]
        sleeps = []

        def fake_monotonic():
            return current_time[0]

        def fake_sleep(seconds):
            sleeps.append(seconds)
            current_time[0] += seconds

        with patch.object(sampler.platform, 'system', return_value='Darwin'), \
                patch.object(sampler, 'sample_once', side_effect=samples), \
                patch.object(sampler.time, 'monotonic',
                             side_effect=fake_monotonic), \
                patch.object(sampler.time, 'sleep',
                             side_effect=fake_sleep), \
                contextlib.redirect_stdout(stdout):
            exit_code = sampler.main([
                '--pid', '456', '--count', '3', '--interval', '0.25',
                '--scenario', 'idle-menu'
            ])
        report = json.loads(stdout.getvalue())
        self.assertEqual(exit_code, 0)
        self.assertEqual(sleeps, [0.25, 0.25])
        self.assertTrue(report['complete'])
        self.assertEqual(report['pid'], 456)
        self.assertEqual(report['scenario'], 'idle-menu')
        self.assertEqual(report['requested_samples'], 3)
        self.assertEqual(report['interval_seconds'], 0.25)
        self.assertEqual([sample['index'] for sample in report['samples']],
                         [0, 1, 2])
        self.assertEqual(
            set(report['samples'][0]),
            {
                'index',
                'timestamp',
                'vmmap_footprint_bytes',
                'vmmap_peak_footprint_bytes',
                'rss_bytes',
                'cpu_percent',
            },
        )

    def test_interval_is_measured_from_sample_start(self):
        current_time = [0.0]
        sleeps = []
        sample = {
            'timestamp': '2026-12-30T00:00:00.000Z',
            'vmmap_footprint_bytes': 1,
            'vmmap_peak_footprint_bytes': 2,
            'rss_bytes': 3,
            'cpu_percent': 4.0,
        }

        def fake_monotonic():
            return current_time[0]

        def fake_sleep(seconds):
            sleeps.append(seconds)
            current_time[0] += seconds

        def slow_sample(pid):
            current_time[0] += 0.4
            return dict(sample)

        with patch.object(sampler.time, 'monotonic',
                          side_effect=fake_monotonic), \
                patch.object(sampler.time, 'sleep',
                             side_effect=fake_sleep), \
                patch.object(sampler, 'sample_once',
                             side_effect=slow_sample):
            report = sampler.collect_report(123, 2, 0.25, 'slow-sample')
        self.assertTrue(report['complete'])
        self.assertEqual(sleeps, [])
        self.assertEqual(len(report['samples']), 2)

    def test_cli_still_emits_json_when_sampling_fails(self):
        first_sample = {
            'timestamp': '2026-12-30T00:00:00.000Z',
            'vmmap_footprint_bytes': 1,
            'vmmap_peak_footprint_bytes': 2,
            'rss_bytes': 3,
            'cpu_percent': 4.0,
        }
        stdout = io.StringIO()
        with patch.object(sampler.platform, 'system', return_value='Darwin'), \
                patch.object(
                    sampler,
                    'sample_once',
                    side_effect=[
                        first_sample,
                        sampler.SamplingError(
                            'vmmap failed with exit status 1')
                    ]), \
                patch.object(sampler.time, 'sleep'), \
                contextlib.redirect_stdout(stdout):
            exit_code = sampler.main(
                ['--pid', '456', '--count', '2', '--interval', '0'])
        report = json.loads(stdout.getvalue())
        self.assertEqual(exit_code, 1)
        self.assertFalse(report['complete'])
        self.assertEqual(report['error'], 'vmmap failed with exit status 1')
        self.assertEqual(len(report['samples']), 1)

    def test_cli_rejects_invalid_arguments_without_sampling(self):
        invalid_cases = [
            ['--pid', '0'],
            ['--pid', '1', '--count', '0'],
            ['--pid', '1', '--interval', '-1'],
            ['--pid', '1', '--interval', 'nan'],
            ['--pid', '1', '--scenario', '   '],
        ]
        for arguments in invalid_cases:
            with self.subTest(arguments=arguments):
                stderr = io.StringIO()
                with patch.object(sampler, 'sample_once') as sample, \
                        contextlib.redirect_stderr(stderr):
                    with self.assertRaises(SystemExit) as raised:
                        sampler.main(arguments)
                self.assertEqual(raised.exception.code, 2)
                sample.assert_not_called()

    def test_cli_requires_macos(self):
        stderr = io.StringIO()
        with patch.object(sampler.platform, 'system', return_value='Linux'), \
                patch.object(sampler, 'sample_once') as sample, \
                contextlib.redirect_stderr(stderr):
            with self.assertRaises(SystemExit) as raised:
                sampler.main(['--pid', '1'])
        self.assertEqual(raised.exception.code, 2)
        self.assertIn('requires macOS', stderr.getvalue())
        sample.assert_not_called()

    def test_summarize_and_budget_enforcement(self):
        mib = 1024 * 1024
        samples = [
            {
                'vmmap_footprint_bytes': 30 * mib,
                'vmmap_peak_footprint_bytes': 45 * mib,
                'rss_bytes': 50 * mib,
                'cpu_percent': 0.5,
            },
            {
                'vmmap_footprint_bytes': 34 * mib,
                'vmmap_peak_footprint_bytes': 52 * mib,
                'rss_bytes': 55 * mib,
                'cpu_percent': 1.0,
            },
            {
                'vmmap_footprint_bytes': 32 * mib,
                'vmmap_peak_footprint_bytes': 48 * mib,
                'rss_bytes': 52 * mib,
                'cpu_percent': 0.7,
            },
        ]
        summary = sampler.summarize_samples(samples)
        self.assertEqual(summary['median_footprint_bytes'], 32 * mib)
        self.assertEqual(summary['max_peak_footprint_bytes'], 52 * mib)
        self.assertEqual(summary['median_rss_bytes'], 52 * mib)
        self.assertEqual(summary['median_cpu_percent'], 0.7)

        budget = {
            'schema_version': 1,
            'scenarios': {
                'idle-startup': {
                    'max_median_footprint_mib': 40.0,
                    'max_peak_footprint_mib': 60.0,
                    'max_median_rss_mib': 80.0,
                }
            },
        }
        ok = sampler.evaluate_budget(summary, budget, 'idle-startup')
        self.assertTrue(ok['passed'])
        self.assertEqual(ok['violations'], [])

        tight = {
            'schema_version': 1,
            'scenarios': {
                'idle-startup': {
                    'max_median_footprint_mib': 20.0,
                    'max_peak_footprint_mib': 40.0,
                }
            },
        }
        failed = sampler.evaluate_budget(summary, tight, 'idle-startup')
        self.assertFalse(failed['passed'])
        self.assertEqual(len(failed['violations']), 2)

    def test_cli_budget_and_output_file(self):
        mib = 1024 * 1024
        sample_data = {
            'timestamp': '2026-12-31T00:00:00.000Z',
            'vmmap_footprint_bytes': 70 * mib,
            'vmmap_peak_footprint_bytes': 80 * mib,
            'rss_bytes': 90 * mib,
            'cpu_percent': 0.2,
        }
        with tempfile.TemporaryDirectory() as tmp:
            budget_path = Path(tmp) / 'budget.json'
            output_path = Path(tmp) / 'report.json'
            budget_path.write_text(
                json.dumps({
                    'schema_version': 1,
                    'scenarios': {
                        'idle-startup': {
                            'max_median_footprint_mib': 64.0
                        }
                    },
                }),
                encoding='utf-8',
            )
            stdout = io.StringIO()
            with patch.object(sampler.platform, 'system', return_value='Darwin'), \
                    patch.object(sampler, 'sample_once', return_value=sample_data), \
                    contextlib.redirect_stdout(stdout):
                code = sampler.main([
                    '--pid',
                    '42',
                    '--scenario',
                    'idle-startup',
                    '--budget',
                    str(budget_path),
                    '--output',
                    str(output_path),
                ])
            self.assertEqual(code, 1)
            written = json.loads(output_path.read_text(encoding='utf-8'))
            self.assertFalse(written['budget']['passed'])
            self.assertEqual(len(written['budget']['violations']), 1)

    def test_repository_memory_budget_file_is_valid(self):
        budget_path = Path(__file__).resolve().parents[1] / 'memory-budget.json'
        budget = json.loads(budget_path.read_text(encoding='utf-8'))
        self.assertEqual(budget['schema_version'], 1)
        self.assertIn('idle-startup', budget['scenarios'])


if __name__ == '__main__':
    unittest.main()
