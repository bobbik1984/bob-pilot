"""Unit tests for the zero-dependency Phase 0 doctor probe."""

from __future__ import annotations

import json
import sys
import unittest

from bob_pilot.doctor import (
    DEFAULT_CLI_TOOLS,
    DEFAULT_OPTIONAL_MODULES,
    collect_environment_report,
    format_report,
)


class DoctorProbeTests(unittest.TestCase):
    def test_report_schema_and_json_roundtrip(self) -> None:
        report = collect_environment_report()
        payload = report.to_dict()

        self.assertIn("os_name", payload)
        self.assertIn("python_version", payload)
        self.assertIn("cli_tools", payload)
        self.assertIn("browsers", payload)
        self.assertIn("optional_modules", payload)
        self.assertEqual(set(payload["cli_tools"].keys()), set(DEFAULT_CLI_TOOLS))
        self.assertEqual(set(payload["browsers"].keys()), {"msedge", "chrome"})
        self.assertEqual(set(payload["optional_modules"].keys()), set(DEFAULT_OPTIONAL_MODULES))

        encoded = json.dumps(payload, ensure_ascii=False)
        decoded = json.loads(encoded)
        self.assertEqual(decoded["python_version"], report.python_version)
        self.assertEqual(decoded["is_windows"], report.is_windows)

    def test_windows_virtual_desktop_geometry(self) -> None:
        if sys.platform != "win32":
            self.skipTest("Windows-specific virtual desktop check")
        report = collect_environment_report()
        self.assertIsNotNone(report.virtual_desktop)
        assert report.virtual_desktop is not None
        self.assertGreater(report.virtual_desktop.width, 0)
        self.assertGreater(report.virtual_desktop.height, 0)
        self.assertGreaterEqual(report.virtual_desktop.monitor_count, 1)

    def test_format_report_contains_header(self) -> None:
        report = collect_environment_report()
        rendered = format_report(report)
        self.assertIn("BobPilot Doctor", rendered)
        self.assertIn("Python:", rendered)
        self.assertIn("CLI:", rendered)


if __name__ == "__main__":
    unittest.main()
