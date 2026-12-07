"""Regressions for desktop evidence, routing, and process ownership."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

spec = importlib.util.spec_from_file_location(
    'desktop_acceptance',
    Path(__file__).resolve().parents[1] / 'desktop-acceptance/run.py')
acceptance = importlib.util.module_from_spec(spec)
spec.loader.exec_module(acceptance)


class DesktopAcceptanceTests(unittest.TestCase):

    def test_inventory_reports_unmapped_and_subset_cases_as_pending(self):
        mac = {case['id']: case for case in acceptance.entries('macos')}
        windows = {case['id']: case for case in acceptance.entries('windows')}
        self.assertEqual(mac['LCH-003']['coverage'], 'subset')
        self.assertEqual(mac['FILE-017']['coverage'], 'unmapped')
        self.assertEqual(windows['W-LCH-01']['coverage'], 'unmapped')
        self.assertTrue(
            all(case['status'] == 'Pending'
                for case in (*mac.values(), *windows.values())))
        with self.assertRaisesRegex(ValueError, 'Unknown case IDs'):
            list(acceptance.entries('macos', ['W-LCH-01']))

    def test_existing_pid_and_bad_input_source_block_without_actions(self):
        native = Mock()
        native.ask.return_value = {
            'interactive': True,
            'ascii_layout': False,
            'existing_pids': [25],
        }
        report = {}
        with self.assertRaisesRegex(acceptance.Blocked,
                                    r'\[25\].*ascii_layout'):
            acceptance.preflight(native, report)
        native.ask.assert_called_once_with('doctor')
        self.assertEqual(report['desktop']['existing_pids'], [25])

    def test_missing_ocr_does_not_block_independent_scenarios(self):
        cases = list(
            acceptance.entries('macos', ['ENV-001', 'ENV-002', 'SET-001']))
        ready = acceptance.ready_cases(cases, {'accessibility': True})
        self.assertEqual([case['id'] for case in ready], ['ENV-001', 'SET-001'])
        self.assertEqual(cases[1]['status'], 'Blocked')

    def test_colored_tracing_fields_are_read_as_plain_text(self):
        with tempfile.TemporaryDirectory() as directory:
            subject = acceptance.MacCase(Mock(), {}, Path(directory), {})
            subject.app_log.write_text(
                'global_hotkeys_registered \x1b[3muniversal_shortcut\x1b[0m=alt+Space',
                encoding='utf-8')
            self.assertIn('universal_shortcut=alt+Space', subject.log_text())

    def test_subset_result_can_pass_without_passing_the_parent(self):
        test_case = next(acceptance.entries('macos', ['LCH-003']))
        with tempfile.TemporaryDirectory() as directory, patch.dict(
                acceptance.SCENARIOS, {'LCH-003': ('partial', False, Mock())}):
            acceptance.run_case(Mock(), {}, Path(directory), test_case)
        self.assertEqual(test_case['scenario_status'], 'Pass')
        self.assertEqual(test_case['status'], 'Pending')

    def test_only_an_observed_mismatch_is_reported_as_failure(self):
        for error, expected_status in [
            (acceptance.ProductFailure('observed regression'), 'Fail'),
            (acceptance.Blocked('OCR not conclusive'), 'Blocked'),
        ]:
            with self.subTest(status=expected_status):
                test_case = next(acceptance.entries('macos', ['ENV-002']))
                scenario = ('cold start', True, Mock(side_effect=error))
                with tempfile.TemporaryDirectory() as directory, patch.dict(
                        acceptance.SCENARIOS, {'ENV-002': scenario}):
                    acceptance.run_case(Mock(), {}, Path(directory), test_case)
                self.assertEqual(test_case['status'], expected_status)

    def test_key_without_expected_value_is_not_sent_again(self):
        native = Mock()
        native.ask.return_value = {'sent': True}
        with tempfile.TemporaryDirectory() as directory:
            subject = acceptance.MacCase(native, {'executable': '/test/app'},
                                         Path(directory), {'id': 'ENV-002'})
            with patch.object(subject,
                              'await_input',
                              side_effect=acceptance.Blocked('focus lost')):
                with self.assertRaisesRegex(acceptance.Blocked, 'focus lost'):
                    subject.type_marker()
        native.ask.assert_called_once_with('type-key',
                                           pid=None,
                                           executable='/test/app',
                                           identifier=acceptance.INPUT_ID,
                                           expected='',
                                           key=acceptance.MARKER_KEYS[0])

    def test_cleanup_fallback_signals_only_the_test_bundle(self):
        native = Mock()
        native.ask.side_effect = acceptance.Blocked('adapter exited')
        own_path = '/different path/Elsewhere.app/Contents/MacOS/Anywhere'
        user_path = '/Applications/Anywhere.app/Contents/MacOS/Anywhere'
        with tempfile.TemporaryDirectory() as directory:
            subject = acceptance.MacCase(native, {'executable': own_path},
                                         Path(directory), {'id': 'ENV-002'})
            subject.launch_requested = True
            with patch.object(acceptance.subprocess,
                              'check_output',
                              side_effect=[
                                  f' 20 {own_path}\n 22 {user_path}\n',
                                  f' 20 {own_path}\n 22 {user_path}\n',
                                  f' 22 {user_path}\n',
                              ]), patch.object(acceptance.os, 'kill') as kill:
                subject.stop()
        kill.assert_called_once_with(20, acceptance.signal.SIGTERM)
        self.assertFalse(subject.launch_requested)


if __name__ == '__main__':
    unittest.main()
