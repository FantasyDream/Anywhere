from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[2]


class ReleaseAssetsTests(unittest.TestCase):

    def test_release_staging_uploads_only_installers_and_verification_metadata(
            self):
        workflow = (ROOT / '.github/workflows/release-assets.yml').read_text()
        macos_workflow = (ROOT / '.github/workflows/macos.yml').read_text()
        self.assertIn('SDK_ARCHIVE_PATH=%s', workflow)
        self.assertIn('ANYWHERE_SDK_ARCHIVE="$SDK_ARCHIVE_PATH"', workflow)
        self.assertIn('Draft contains a non-installer release asset', workflow)
        self.assertIn('.app_notarization_id', workflow)
        self.assertIn('--app-notarization', macos_workflow)
        self.assertNotIn('copy_checked sdk', workflow)
        self.assertNotIn('copy_checked "$arch" "$archive"', workflow)
        self.assertNotIn('copy_checked windows "$archive"', workflow)
        self.assertNotIn('assets/$sdk_archive', workflow)
        self.assertNotIn('assets/$archive', workflow)


if __name__ == '__main__':
    unittest.main()
